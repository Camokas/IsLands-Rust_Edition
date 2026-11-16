//! Tree, cactus and structure visuals: the sprite geometry of each prototype and the per-instance
//! data the billboard shader needs. Data: data/trees_visual.json and data/structs_visual.json (exported from Unity).
//!
//! Unity draws these with a billboard vertex stage (Shader Graph "VertexDescription.Position" in TreeShad and
//! DefBillboardShad): the offset of a vertex from its object origin `O` is turned about world Y so the sprite
//! faces the camera, then the object matrix is applied once more:
//!     vsub  = L * v                       (v: sprite vertex in renderer space, L: linear part of the object matrix)
//!     out   = Ry(theta) * vsub            theta = atan2(cam.x - O.x, cam.z - O.z)
//!     world = O + L * out
//! The matrix is applied twice on purpose: the original shader passes a world-space offset back as object space.
//! The GPU does the camera-dependent part; this module only prepares `(v, O, L, uv)` per vertex.
use glam::{Quat, Vec3};
use serde::Deserialize;
use std::collections::HashMap;

/// Material a batch is drawn with: trees and cacti use TreeMat (TreeShad, screen-space dither near the
/// camera), ores, mushrooms, bones and potato plants use DefBillboardMat (DefBillboardShad, alpha cut 0.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatKind {
    Tree,
    Billboard,
}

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

/// One sprite of a prototype, in the space its vertices are given in.
#[derive(Clone, Debug)]
pub struct LocalMesh {
    pub texture: String,
    pub kind: MatKind,
    /// Vertices in renderer space (structures) or in tree-root space (trees, with identity `lin` and zero `pivot`).
    pub verts: Vec<[f32; 3]>,
    /// Texture coordinates in image space (origin top-left, v grows downwards).
    pub uvs: Vec<[f32; 2]>,
    pub tris: Vec<u32>,
    /// Origin of the renderer in root space.
    pub pivot: [f32; 3],
    /// Linear part of the renderer-to-root matrix, as columns (image of each axis).
    pub lin: [[f32; 3]; 3],
}

/// Floats per vertex: v (3), origin O (3), columns c0..c2 of the object linear part (9), uv (2).
pub const VERT_FLOATS: usize = 17;
pub type TreeVert = [f32; VERT_FLOATS];

/// A batch of billboard vertices for one texture and one material.
#[derive(Clone, Debug)]
pub struct TreeBatch {
    pub texture: String,
    pub kind: MatKind,
    pub verts: Vec<TreeVert>,
    pub idx: Vec<u32>,
}

const IDENTITY: [[f32; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

/// Transforms a sprite vertex by the quaternion path (`localPosition`, `localRotation`, `localScale`).
fn to_local(r: &SpriteRenderer, v: [f32; 2]) -> [f32; 3] {
    let q = Quat::from_xyzw(r.rot[0], r.rot[1], r.rot[2], r.rot[3]);
    let s = Vec3::new(r.scale[0] * v[0], r.scale[1] * v[1], 0.0);
    let p = q * s + Vec3::from_array(r.pos);
    p.to_array()
}

fn local_mesh(r: &SpriteRenderer, kind: MatKind) -> LocalMesh {
    let (verts, pivot, lin) = match &r.matrix {
        // structure: the sprite keeps its renderer space; origin and axes come from the matrix to the prefab root
        Some(m) => (
            r.vertices.iter().map(|v| [v[0], v[1], 0.0]).collect(),
            [m[3], m[7], m[11]],
            [[m[0], m[4], m[8]], [m[1], m[5], m[9]], [m[2], m[6], m[10]]],
        ),
        // tree: the combined sprite is laid out in the tree root, which is the instance origin
        None => (r.vertices.iter().map(|&v| to_local(r, v)).collect(), [0.0; 3], IDENTITY),
    };
    LocalMesh {
        texture: texture_key(&r.texture),
        kind,
        verts,
        // Unity uv origin is bottom-left; the exported image has its origin at the top-left
        uvs: r.uv.iter().map(|uv| [uv[0], 1.0 - uv[1]]).collect(),
        tris: r.triangles.clone(),
        pivot,
        lin,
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
        let kind = match p.kind.as_str() {
            "tree" | "cactus" => MatKind::Tree,
            _ => MatKind::Billboard,
        };
        let mut meshes = vec![local_mesh(&p.main, kind)];
        if let Some(top) = &p.top {
            meshes.push(local_mesh(top, kind));
        }
        out.insert(p.id, meshes);
    }
    out
}

/// `Quaternion.Euler(0, rotY, 0)` times uniform scale: the columns are the images of the axes.
fn root_linear(rot_y_deg: f32, scale: f32) -> [[f32; 3]; 3] {
    let (s, c) = rot_y_deg.to_radians().sin_cos();
    [[c * scale, 0.0, -s * scale], [0.0, scale, 0.0], [s * scale, 0.0, c * scale]]
}

/// `cols * v` for a 3x3 matrix given by its columns.
fn mul_cols(cols: &[[f32; 3]; 3], v: [f32; 3]) -> [f32; 3] {
    let mut out = [0.0; 3];
    for r in 0..3 {
        out[r] = cols[0][r] * v[0] + cols[1][r] * v[1] + cols[2][r] * v[2];
    }
    out
}

/// Billboard batches of one instance: `position` is the instance origin, `rot_y` in degrees, `scale` uniform.
pub fn instance_batches(meshes: &[LocalMesh], position: [f32; 3], rot_y_deg: f32, scale: f32) -> Vec<TreeBatch> {
    let l_root = root_linear(rot_y_deg, scale);
    let mut out: Vec<TreeBatch> = Vec::new();
    for m in meshes {
        let pivot_w = mul_cols(&l_root, m.pivot);
        let origin = [position[0] + pivot_w[0], position[1] + pivot_w[1], position[2] + pivot_w[2]];
        let lc = [
            mul_cols(&l_root, m.lin[0]),
            mul_cols(&l_root, m.lin[1]),
            mul_cols(&l_root, m.lin[2]),
        ];
        let batch = match out.iter_mut().find(|b| b.texture == m.texture && b.kind == m.kind) {
            Some(b) => b,
            None => {
                out.push(TreeBatch { texture: m.texture.clone(), kind: m.kind, verts: Vec::new(), idx: Vec::new() });
                out.last_mut().unwrap()
            }
        };
        let base = batch.verts.len() as u32;
        for (v, uv) in m.verts.iter().zip(m.uvs.iter()) {
            let mut row = [0.0f32; VERT_FLOATS];
            row[0..3].copy_from_slice(v);
            row[3..6].copy_from_slice(&origin);
            row[6..9].copy_from_slice(&lc[0]);
            row[9..12].copy_from_slice(&lc[1]);
            row[12..15].copy_from_slice(&lc[2]);
            row[15..17].copy_from_slice(uv);
            batch.verts.push(row);
        }
        batch.idx.extend(m.tris.iter().map(|&t| base + t));
    }
    out
}

/// CPU reference of the billboard vertex stage in tree.wgsl (used by tests only).
pub fn billboard_world(vert: &TreeVert, cam: [f32; 3]) -> [f32; 3] {
    let (v, o) = ([vert[0], vert[1], vert[2]], [vert[3], vert[4], vert[5]]);
    let c = [[vert[6], vert[7], vert[8]], [vert[9], vert[10], vert[11]], [vert[12], vert[13], vert[14]]];
    let vs = mul_cols(&c, v);
    let (dx, dz) = (cam[0] - o[0], cam[2] - o[2]);
    let th = if dx * dx + dz * dz <= 1e-8 { 0.0 } else { dx.atan2(dz) };
    let (s, co) = th.sin_cos();
    let r = [co * vs[0] + s * vs[2], vs[1], co * vs[2] - s * vs[0]];
    let off = mul_cols(&c, r);
    [o[0] + off[0], o[1] + off[1], o[2] + off[2]]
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
        assert_eq!(oak[0].kind, MatKind::Tree);
    }

    #[test]
    fn structure_is_billboard_material() {
        let json = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/data/structs_visual.json")).unwrap();
        let v = load_visuals(&json);
        let any = v.values().next().expect("structures");
        assert_eq!(any[0].kind, MatKind::Billboard);
    }

    #[test]
    fn quarter_turn_root_maps_x_to_minus_z() {
        // Unity Euler(0, 90, 0): +X maps to -Z
        let m = LocalMesh {
            texture: "t".into(),
            kind: MatKind::Tree,
            verts: vec![[1.0, 0.0, 0.0]],
            uvs: vec![[0.0, 0.0]],
            tris: vec![],
            pivot: [0.0; 3],
            lin: IDENTITY,
        };
        let b = instance_batches(&[m], [0.0, 0.0, 0.0], 90.0, 1.0);
        let c0 = [b[0].verts[0][6], b[0].verts[0][7], b[0].verts[0][8]];
        assert!(c0[0].abs() < 1e-5 && (c0[2] + 1.0).abs() < 1e-5, "{c0:?}");
    }

    #[test]
    fn billboard_faces_camera() {
        // A flat sprite in the XY plane (normal +Z). Seen from +X the sprite must turn so its normal points at the camera.
        let m = LocalMesh {
            texture: "t".into(),
            kind: MatKind::Tree,
            verts: vec![[1.0, 0.0, 0.0]],
            uvs: vec![[0.0, 0.0]],
            tris: vec![],
            pivot: [0.0; 3],
            lin: IDENTITY,
        };
        let b = instance_batches(&[m], [0.0, 0.0, 0.0], 0.0, 1.0);
        let w = billboard_world(&b[0].verts[0], [10.0, 0.0, 0.0]);
        // +X vertex turns to -Z for a camera on +X (theta = 90 deg): normal (0,0,1) -> (1,0,0)
        assert!(w[0].abs() < 1e-5 && (w[2] + 1.0).abs() < 1e-5, "{w:?}");
        let front = billboard_world(&b[0].verts[0], [0.0, 0.0, 10.0]);
        assert!((front[0] - 1.0).abs() < 1e-5 && front[2].abs() < 1e-5, "{front:?}");
    }
}
