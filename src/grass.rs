//! GPU grass: a port of `GrassGPUManager` (candidate placement, sprite layers, instance matrices).
//! Pure logic: no rendering here. The billboard and shading live in `grass.wgsl`.
//!
//! Placement follows `CollectCandidatesLikeStructures` (2D noise on the cell centre, owner chunk by
//! `cellSize`, top-block filter, height filter, spawn roll), then `DeduplicateCandidates` (first candidate per
//! integer cell) and `maxPerChunk` truncation (first N, no shuffle). `FillProtoState` picks the sprite layer,
//! scale, rotation and offset from `Hash3(cell, worldSeed)`.
//!
//! Not ported yet: `FilterOutOccupied` (structure occupancy), removal of grass when a block is mined
//! (`RemoveAtWorld`), grass drops, and the frustum test (chunks are culled by distance only).
use crate::chunk::{DEPTH, WIDTH};
use crate::flora::{build_surface, clamp01, dedupe, hash3, height_from_bottom01, mix_seed, owned_by_chunk, sidx, Surface};
use crate::fnl::open_simplex2_2d;
use crate::store::World;
use serde::Deserialize;

/// Grass is drawn within `(DrawDistance + 2) * ChunkData.Width * GrassDrawDist` of the player:
/// `(16 + 2) * 16 * 0.5`, with the default settings (`SettingsSaver`).
pub const GRASS_RADIUS: f32 = 144.0;

/// The atlas all grass sprites are cut from (`GrassAtlas.psd`, exported).
pub const GRASS_ATLAS_PNG: &str = "Art_Sprites_World_Flora_Grass_GrassAtlas.png";

/// Floats per instance: origin (3), basis columns c0, c1, c2 (9), atlas rect x, y_top, w, h (4).
pub const INSTANCE_FLOATS: usize = 16;

/// One sprite of a grass prototype (`StructurePrototype.sprites[i]`), with its rect in the Unity sprite sheet.
#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct GrassSprite {
    pub png: String,
    pub png_w: u32,
    pub png_h: u32,
    pub name: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub weight: f32,
}

#[derive(Deserialize)]
struct SpriteEntry {
    id: String,
    sprites: Vec<GrassSprite>,
}

#[derive(Deserialize)]
struct SpriteFile {
    protos: Vec<SpriteEntry>,
}

/// The fields of `data/flora_protos.json` that grass placement uses.
#[derive(Deserialize)]
struct RawProto {
    id: String,
    kind: String,
    code_hash: i32,
    variant_index: i32,
    noise_seed: i32,
    noise_freq: f32,
    noise_threshold: f32,
    height01: [f32; 2],
    spawn_chance: f32,
    grid_step: f32,
    #[serde(default)]
    allowed_top: Vec<u8>,
    max_slope: f32,
    #[serde(default)]
    allowed_biomes: Vec<i32>,
    uniform_scale: [f32; 2],
    y_rot_jitter: [f32; 2],
    random_offset_xz: [f32; 2],
    gpu_base_rotation: [f32; 3],
    cell_size: f32,
    y_offset: f32,
    max_per_chunk: i32,
}

#[derive(Deserialize)]
struct RawFile {
    protos: Vec<RawProto>,
}

/// A grass prototype that is rendered on the GPU (`renderViaGPU` with sprites).
#[derive(Clone, Debug)]
pub struct GrassProto {
    pub id: String,
    pub code_hash: i32,
    pub variant_index: i32,
    pub noise_seed: i32,
    pub noise_freq: f32,
    pub noise_threshold: f32,
    pub height01: [f32; 2],
    pub spawn_chance: f32,
    pub grid_step: f32,
    pub allowed_top: Vec<u8>,
    pub max_slope: f32,
    pub allowed_biomes: Vec<i32>,
    pub uniform_scale: [f32; 2],
    pub y_rot_jitter: [f32; 2],
    pub random_offset_xz: [f32; 2],
    pub gpu_base_rotation: [f32; 3],
    pub cell_size: f32,
    pub y_offset: f32,
    pub max_per_chunk: i32,
    pub sprites: Vec<GrassSprite>,
    /// `BuildWeightsCdf`: cumulative normalised weights, the last one is 1.
    pub cdf: Vec<f32>,
}

/// Builds the grass prototypes from `flora_protos.json` (parameters) and `grass_protos.json` (sprites).
pub fn load_grass_protos(flora_json: &str, grass_json: &str) -> Vec<GrassProto> {
    let raw: RawFile = serde_json::from_str(flora_json).expect("flora_protos.json");
    let sprites: SpriteFile = serde_json::from_str(grass_json).expect("grass_protos.json");
    let mut out = Vec::new();
    for p in raw.protos.into_iter().filter(|p| p.kind == "grass") {
        let Some(entry) = sprites.protos.iter().find(|e| e.id == p.id) else { continue };
        if entry.sprites.is_empty() {
            continue;
        }
        let cdf = weights_cdf(&entry.sprites);
        out.push(GrassProto {
            id: p.id,
            code_hash: p.code_hash,
            variant_index: p.variant_index,
            noise_seed: p.noise_seed,
            noise_freq: p.noise_freq,
            noise_threshold: p.noise_threshold,
            height01: p.height01,
            spawn_chance: p.spawn_chance,
            grid_step: p.grid_step,
            allowed_top: p.allowed_top,
            max_slope: p.max_slope,
            allowed_biomes: p.allowed_biomes,
            uniform_scale: p.uniform_scale,
            y_rot_jitter: p.y_rot_jitter,
            random_offset_xz: p.random_offset_xz,
            gpu_base_rotation: p.gpu_base_rotation,
            cell_size: p.cell_size,
            y_offset: p.y_offset,
            max_per_chunk: p.max_per_chunk,
            sprites: entry.sprites.clone(),
            cdf,
        });
    }
    out
}

/// `BuildWeightsCdf` from GrassGPUManager.
pub fn weights_cdf(sprites: &[GrassSprite]) -> Vec<f32> {
    let n = sprites.len();
    let mut w: Vec<f32> = sprites.iter().map(|s| s.weight.max(0.0)).collect();
    let mut sum: f32 = w.iter().sum();
    if sum <= 0.0 {
        sum = 1.0;
    }
    let mut acc = 0.0;
    for v in w.iter_mut() {
        acc += *v / sum;
        *v = acc;
    }
    if n > 0 {
        w[n - 1] = 1.0;
    }
    w
}

/// `CollectCandidatesLikeStructures` for one island and one prototype.
fn collect_island(isl: &crate::island::Island, cx: i32, cz: i32, surface: &Surface, proto: &GrassProto, noise_seed: i32, mix: i32, out: &mut Vec<[f32; 3]>) {
    let base_x = cx * WIDTH as i32;
    let base_z = cz * DEPTH as i32;
    let stride = proto.grid_step.round().max(1.0) as usize;
    let cell = proto.cell_size.max(0.25);
    let check_slope = proto.max_slope < 60.0;
    let spawn = clamp01(proto.spawn_chance);
    if spawn <= 0.0 {
        return;
    }
    let mut lx = 0;
    while lx < WIDTH {
        let wx = base_x + lx as i32;
        let mut lz = 0;
        while lz < DEPTH {
            let wz = base_z + lz as i32;
            if owned_by_chunk(cx, cz, wx as f32 + 0.5, wz as f32 + 0.5, cell) {
                let i = sidx(lx, lz);
                if surface.valid[i] {
                    let wy = surface.heights[i];
                    let top = surface.tops[i];
                    let top_ok = proto.allowed_top.is_empty() || proto.allowed_top.contains(&top);
                    if top_ok {
                        let h01 = height_from_bottom01(isl, [wx as f32 + 0.5, wy as f32 + 0.5, wz as f32 + 0.5]);
                        let h_ok = h01 >= proto.height01[0] && h01 <= proto.height01[1];
                        let slope_ok = !(check_slope && surface.slopes[i] > proto.max_slope);
                        if h_ok && slope_ok {
                            let n = open_simplex2_2d(noise_seed, proto.noise_freq, wx as f32 + 0.5, wz as f32 + 0.5);
                            let n01 = 0.5 * (n + 1.0);
                            if n01 >= proto.noise_threshold {
                                let h = hash3(wx, wy, wz, mix);
                                let roll = (h & 0x7FFF_FFFF) as f32 / i32::MAX as f32;
                                if roll < spawn {
                                    out.push([wx as f32 + 0.5, wy as f32 + 1.5001, wz as f32 + 0.5]);
                                }
                            }
                        }
                    }
                }
            }
            lz += stride;
        }
        lx += stride;
    }
}

/// Candidate positions of one prototype in chunk (cx, cz), after deduplication and the `maxPerChunk` cut.
pub fn candidates_for_chunk(world: &World, proto: &GrassProto, cx: i32, cz: i32, world_seed: i32) -> Vec<[f32; 3]> {
    let Some(chunk) = world.chunk(cx, cz) else { return Vec::new() };
    let mut idx = Vec::new();
    world.index.for_chunk(cx, cz, &mut idx);
    let surface = build_surface(&chunk.types);
    let mix = mix_seed(world_seed, proto.code_hash, proto.variant_index);
    let noise_seed = world_seed.wrapping_add(proto.noise_seed);
    let mut all: Vec<[f32; 3]> = Vec::new();
    for &ii in &idx {
        let isl = &world.index.islands[ii as usize];
        if !proto.allowed_biomes.is_empty() && !proto.allowed_biomes.contains(&isl.biome) {
            continue;
        }
        collect_island(isl, cx, cz, &surface, proto, noise_seed, mix, &mut all);
    }
    dedupe(&mut all);
    if proto.max_per_chunk > 0 && all.len() > proto.max_per_chunk as usize {
        all.truncate(proto.max_per_chunk as usize);
    }
    all
}

/// Column-major 3x3 matrix: `m[j]` is column j.
type Mat3 = [[f32; 3]; 3];

fn mat_mul(a: &Mat3, b: &Mat3) -> Mat3 {
    let mut out = [[0.0f32; 3]; 3];
    for j in 0..3 {
        for k in 0..3 {
            for r in 0..3 {
                out[j][r] += a[k][r] * b[j][k];
            }
        }
    }
    out
}

/// `Quaternion.Euler(x, y, z)` in degrees as a matrix: R = Ry * Rx * Rz (z is applied first).
pub fn euler_matrix(x_deg: f32, y_deg: f32, z_deg: f32) -> Mat3 {
    let (sx, cx) = x_deg.to_radians().sin_cos();
    let (sy, cy) = y_deg.to_radians().sin_cos();
    let (sz, cz) = z_deg.to_radians().sin_cos();
    let rx: Mat3 = [[1.0, 0.0, 0.0], [0.0, cx, sx], [0.0, -sx, cx]];
    let ry: Mat3 = [[cy, 0.0, -sy], [0.0, 1.0, 0.0], [sy, 0.0, cy]];
    let rz: Mat3 = [[cz, sz, 0.0], [-sz, cz, 0.0], [0.0, 0.0, 1.0]];
    mat_mul(&ry, &mat_mul(&rx, &rz))
}

/// One grass instance (16 floats, see `INSTANCE_FLOATS`) from a candidate position: `FillProtoState`.
pub fn instance(proto: &GrassProto, p: [f32; 3], world_seed: i32) -> [f32; INSTANCE_FLOATS] {
    let (bx, by, bz) = (p[0].floor() as i32, p[1].floor() as i32, p[2].floor() as i32);
    let h = hash3(bx, by, bz, world_seed);
    let r01 = ((h >> 8) & 0x7F_FFFF) as f32 / 0x7F_FFFF as f32;
    let s01 = ((h >> 1) & 0x7FFF) as f32 / 32767.0;
    let (min_s, max_s) = (proto.uniform_scale[0].min(proto.uniform_scale[1]), proto.uniform_scale[0].max(proto.uniform_scale[1]));
    let scl = (min_s + (max_s - min_s) * s01).max(0.01);
    let rot = proto.y_rot_jitter[0] + (proto.y_rot_jitter[1] - proto.y_rot_jitter[0]) * r01;
    let layer = proto.cdf.iter().position(|&w| r01 <= w).unwrap_or(0);
    let off_min = proto.random_offset_xz[0];
    let off_range = (proto.random_offset_xz[1] - off_min).max(0.0);
    let off_x = off_min + off_range * (((h >> 16) & 0xFFFF) as f32 / 65535.0);
    let off_z = off_min + off_range * ((h & 0xFFFF) as f32 / 65535.0);
    let pos = [p[0] + off_x, p[1] + proto.y_offset, p[2] + off_z];
    let b = proto.gpu_base_rotation;
    let r = euler_matrix(b[0], b[1] + rot, b[2]);
    // TRS(pos, rotation, scale): the linear part is R * S
    let cols = [
        [r[0][0] * scl, r[0][1] * scl, r[0][2] * scl],
        [r[1][0] * scl, r[1][1] * scl, r[1][2] * scl],
        [r[2][0] * scl, r[2][1] * scl, r[2][2] * scl],
    ];
    let s = &proto.sprites[layer.min(proto.sprites.len() - 1)];
    // Unity sprite rects count rows from the bottom; the exported PNG counts from the top
    let rect_top = s.png_h as f32 - s.y - s.h;
    [
        pos[0], pos[1], pos[2], //
        cols[0][0], cols[0][1], cols[0][2], //
        cols[1][0], cols[1][1], cols[1][2], //
        cols[2][0], cols[2][1], cols[2][2], //
        s.x, rect_top, s.w, s.h,
    ]
}

/// All grass instances of chunk (cx, cz), `INSTANCE_FLOATS` floats each.
pub fn instances_for_chunk(world: &World, protos: &[GrassProto], cx: i32, cz: i32, world_seed: i32) -> Vec<f32> {
    let mut out = Vec::new();
    for proto in protos {
        for p in candidates_for_chunk(world, proto, cx, cz, world_seed) {
            out.extend_from_slice(&instance(proto, p, world_seed));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const FLORA: &str = include_str!("../data/flora_protos.json");
    const GRASS: &str = include_str!("../data/grass_protos.json");

    #[test]
    fn loads_the_rendered_grass_prototypes() {
        let protos = load_grass_protos(FLORA, GRASS);
        assert_eq!(protos.len(), 13);
        let plains = protos.iter().find(|p| p.id == "Plains Grass").unwrap();
        assert_eq!(plains.sprites.len(), 3);
        for (got, want) in plains.cdf.iter().zip([1.0 / 3.0, 2.0 / 3.0, 1.0]) {
            assert!((got - want).abs() < 1e-6);
        }
        assert_eq!(plains.noise_threshold, 0.75);
    }

    #[test]
    fn every_grass_sprite_is_in_the_grass_atlas() {
        let protos = load_grass_protos(FLORA, GRASS);
        assert!(protos.iter().flat_map(|p| p.sprites.iter()).all(|s| s.png == GRASS_ATLAS_PNG && s.png_w == 812 && s.png_h == 256));
    }

    #[test]
    fn euler_zero_is_identity_and_y_matches_unity_axis() {
        let id = euler_matrix(0.0, 0.0, 0.0);
        assert_eq!(id, [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]);
        // Ry(90): +X goes to -Z (x' = c*x + s*z, z' = c*z - s*x)
        let r = euler_matrix(0.0, 90.0, 0.0);
        let v = [1.0, 0.0, 0.0];
        let out = [0, 1, 2].map(|row| r[0][row] * v[0] + r[1][row] * v[1] + r[2][row] * v[2]);
        assert!((out[0]).abs() < 1e-6 && (out[2] + 1.0).abs() < 1e-6, "{out:?}");
    }

    #[test]
    fn instance_takes_a_sprite_rect_in_png_rows() {
        let protos = load_grass_protos(FLORA, GRASS);
        let plains = protos.iter().find(|p| p.id == "Plains Grass").unwrap();
        let inst = instance(plains, [10.5, 40.0, 7.5], 12345);
        // the rect is one of the three sprites; Unity rows count from the bottom of the 256 px atlas
        let found = plains.sprites.iter().any(|s| s.x == inst[12] && 256.0 - s.y - s.h == inst[13] && s.w == inst[14] && s.h == inst[15]);
        assert!(found, "{:?}", &inst[12..16]);
        // unit scale, no rotation: the basis is the identity
        assert!((inst[3] - 1.0).abs() < 1e-6 && (inst[7] - 1.0).abs() < 1e-6 && (inst[11] - 1.0).abs() < 1e-6);
    }
}
