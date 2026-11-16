//! Tree and cactus visuals: the combined sprite mesh that the original game draws for each tree
//! (`EcsTreeWorldBridge.BuildCombinedSpriteMesh`) and its per-instance transform
//! (`Matrix4x4.TRS(position, Euler(0, rotY, 0), scale)`). Data: data/trees_visual.json (exported from Unity).
use glam::{Quat, Vec3};
use serde::Deserialize;
use std::collections::HashMap;

#[derive(Deserialize, Debug)]
pub struct SpriteRenderer {
    pub texture: String,
    pub sprite: String,
    pub rect: [f32; 4],
    pub ppu: f32,
    pub pivot: [f32; 2],
    pub vertices: Vec<[f32; 2]>,
    pub uv: Vec<[f32; 2]>,
    pub triangles: Vec<u32>,
    pub pos: [f32; 3],
    pub rot: [f32; 4],
    pub scale: [f32; 3],
    /// Row-major 4x4 matrix from the renderer up to the prefab root (structures only).
    #[serde(default)]
    pub matrix: Option<Vec<f32>>,
}

#[derive(Deserialize, Debug)]
pub struct ProtoVisual {
    pub id: String,
    pub kind: String,
    pub variant: i32,
    pub main: SpriteRenderer,
    pub top: Option<SpriteRenderer>,
}

#[derive(Deserialize)]
struct File {
    protos: Vec<ProtoVisual>,
}

/// One sprite of a tree in tree-local space, ready to be transformed by an instance matrix.
#[derive(Clone, Debug)]
pub struct LocalMesh {
    pub texture: String,
    pub verts: Vec<[f32; 3]>,
    /// Texture coordinates in image space (origin top-left, v grows downwards).
    pub uvs: Vec<[f32; 2]>,
    pub tris: Vec<u32>,
}

/// A batch of world-space vertices (x, y, z, u, v) for one texture.
#[derive(Clone, Debug, Default)]
pub struct TreeBatch {
    pub texture: String,
    pub verts: Vec<[f32; 5]>,
    pub idx: Vec<u32>,
}

/// Transforms sprite-local vertices exactly like `Matrix4x4.TRS(renderer.localPosition, localRotation, localScale)`.
fn to_local(r: &SpriteRenderer, v: [f32; 2]) -> [f32; 3] {
    if let Some(m) = &r.matrix {
        let x = m[0] * v[0] + m[1] * v[1] + m[3];
        let y = m[4] * v[0] + m[5] * v[1] + m[7];
        let z = m[8] * v[0] + m[9] * v[1] + m[11];
        return [x, y, z];
    }
    let q = Quat::from_xyzw(r.rot[0], r.rot[1], r.rot[2], r.rot[3]);
    let s = Vec3::new(r.scale[0] * v[0], r.scale[1] * v[1], 0.0);
    let p = q * s + Vec3::from_array(r.pos);
    p.to_array()
}

/// Layer offset along the sprite normal (towards the viewer, -Z), so the top sprite is drawn in front of the main one.
pub const LAYER_OFFSET: f32 = 0.01;

fn local_mesh(r: &SpriteRenderer, layer: u32) -> LocalMesh {
    LocalMesh {
        texture: texture_key(&r.texture),
        verts: r.vertices.iter().map(|&v| { let mut p = to_local(r, v); p[2] -= LAYER_OFFSET * layer as f32; p }).collect(),
        // Unity uv origin is bottom-left; the exported image has its origin at the top-left
        uvs: r.uv.iter().map(|uv| [uv[0], 1.0 - uv[1]]).collect(),
        tris: r.triangles.clone(),
    }
}

/// Texture key used by the renderer: the asset path as exported by Unity.
pub fn texture_key(asset_path: &str) -> String {
    asset_path.to_string()
}

/// Visuals of trees, cacti and structures (ore, mushroom, bones, potato) in one map keyed by prototype id.
pub fn load_all_visuals() -> HashMap<String, Vec<LocalMesh>> {
    let mut all = load_visuals(include_str!("../data/trees_visual.json"));
    all.extend(load_visuals(include_str!("../data/structs_visual.json")));
    all
}

/// Local meshes per prototype id (main sprite first, then the top sprite).
pub fn load_visuals(json: &str) -> HashMap<String, Vec<LocalMesh>> {
    let f: File = serde_json::from_str(json).expect("trees_visual.json");
    let mut out = HashMap::new();
    for p in f.protos {
        let mut meshes = vec![local_mesh(&p.main, 0)];
        if let Some(top) = &p.top {
            meshes.push(local_mesh(top, 1));
        }
        out.insert(p.id, meshes);
    }
    out
}

/// World-space batches of one tree instance: `position` is the spawn point, `rot_y` in degrees.
pub fn instance_batches(meshes: &[LocalMesh], position: [f32; 3], rot_y_deg: f32, scale: f32) -> Vec<TreeBatch> {
    let (s, c) = rot_y_deg.to_radians().sin_cos();
    let mut out: Vec<TreeBatch> = Vec::new();
    for m in meshes {
        let batch = match out.iter_mut().find(|b| b.texture == m.texture) {
            Some(b) => b,
            None => {
                out.push(TreeBatch { texture: m.texture.clone(), verts: Vec::new(), idx: Vec::new() });
                out.last_mut().unwrap()
            }
        };
        let base = batch.verts.len() as u32;
        for (v, uv) in m.verts.iter().zip(m.uvs.iter()) {
            // Euler(0, rotY, 0) followed by uniform scale, then the instance position
            let (x, y, z) = (v[0] * scale, v[1] * scale, v[2] * scale);
            let wx = c * x + s * z + position[0];
            let wz = -s * x + c * z + position[2];
            let wy = y + position[1];
            batch.verts.push([wx, wy, wz, uv[0], uv[1]]);
        }
        batch.idx.extend(m.tris.iter().map(|&t| base + t));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_exported_visuals() {
        let json = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/data/trees_visual.json")).unwrap();
        let v = load_visuals(&json);
        let oak = v.get("Oak 0").expect("Oak 0");
        assert_eq!(oak.len(), 2, "main and top sprite");
        assert!(oak[0].verts.len() >= 4);
        assert!(oak[0].tris.len() % 3 == 0);
    }

    #[test]
    fn rotation_quarter_turn_maps_x_to_minus_z() {
        // Unity Euler(0, 90, 0): +X maps to -Z
        let m = LocalMesh { texture: "t".into(), verts: vec![[1.0, 0.0, 0.0]], uvs: vec![[0.0, 0.0]], tris: vec![] };
        let b = instance_batches(&[m], [0.0, 0.0, 0.0], 90.0, 1.0);
        let v = b[0].verts[0];
        assert!((v[0]).abs() < 1e-5 && (v[2] + 1.0).abs() < 1e-5, "{v:?}");
    }
}
