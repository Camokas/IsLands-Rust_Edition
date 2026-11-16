//! Block structures (ruins, bridges, houses ...) written into chunks by `BlockStructureWorldGenerator`
//! (ApplyToChunkBudgeted). Parameters come from the exported `BlockStructuresDatabase` asset and the
//! block templates printed by ClaudeFloraDump (data/block_structures.json, database order).
use crate::blocks::is_solid;
use crate::chunk::{index_of, DEPTH, HEIGHT, WIDTH};
use crate::fnl::open_simplex2_3d;
use crate::island::Island;
use serde::Deserialize;
use std::sync::OnceLock;

#[derive(Deserialize, Debug)]
pub struct BsProto {
    pub id: String,
    pub allowed_biomes: Vec<i32>,
    pub seed_offset: i32,
    pub frequency: f32,
    pub threshold: f32,
    pub spawn_chance: f32,
    pub grid_step: i32,
    pub max_per_chunk: i32,
    pub y_offset_min: i32,
    pub y_offset_max: i32,
    /// `BlockStructuresDatabase.RotationMask` bits: Deg0=1, Deg90=2, Deg180=4, Deg270=8.
    pub rotation_mask: i32,
    pub require_inside_chunk: bool,
    pub replace_only_air: bool,
    pub bounds_min: [i32; 3],
    pub bounds_size: [i32; 3],
    /// (x, y, z, block type) in template order.
    pub blocks: Vec<[i32; 4]>,
}

#[derive(Deserialize)]
struct File {
    protos: Vec<BsProto>,
}

/// Prototypes in database order (parsed once).
pub fn protos() -> &'static [BsProto] {
    static P: OnceLock<Vec<BsProto>> = OnceLock::new();
    P.get_or_init(|| {
        let f: File = serde_json::from_str(include_str!("../data/block_structures.json")).expect("block_structures.json");
        f.protos
    })
}

/// `StablePrototypeHash`: FNV-1a over UTF-16 code units, non-negative.
pub fn stable_hash(id: &str) -> i32 {
    let mut h: u32 = 2166136261;
    for c in id.encode_utf16() {
        h ^= c as u32;
        h = h.wrapping_mul(16777619);
    }
    (h & 0x7FFF_FFFF) as i32
}

/// `Hash3` of BlockStructureWorldGenerator (identical to the tree/structure hash).
fn hash3(x: i32, y: i32, z: i32, seed: i32) -> i32 {
    let mut h: u32 = 2166136261;
    h = (h ^ (x.wrapping_mul(73856093) as u32)).wrapping_mul(16777619);
    h = (h ^ (y.wrapping_mul(19349663) as u32)).wrapping_mul(16777619);
    h = (h ^ (z.wrapping_mul(83492791) as u32)).wrapping_mul(16777619);
    h ^= seed as u32;
    (h & 0x7FFF_FFFF) as i32
}

/// `IslandData.SignedDistance` for islands without detail noise layers (the game data has none).
pub fn signed_distance(isl: &Island, w: [f32; 3]) -> f32 {
    let px = (w[0] - isl.center[0]) / isl.scale[0];
    let py = (w[1] - isl.center[1]) / isl.scale[1];
    let pz = (w[2] - isl.center[2]) / isl.scale[2];
    let dist = (px * px + py * py + pz * pz).sqrt();
    let n_shape = if isl.has_shape {
        crate::fnl::open_simplex2_2d(isl.shape_seed, isl.shape_freq, px, pz)
    } else {
        0.0
    };
    let r_eff = isl.radius * (1.0 + isl.shape_warp * n_shape);
    r_eff - dist
}

/// `PickIslandAt`: island with the largest positive signed distance (first one on ties).
fn pick_island<'a>(islands: &[&'a Island], w: [f32; 3]) -> Option<&'a Island> {
    let mut best: Option<&Island> = None;
    let mut best_sdf = f32::NEG_INFINITY;
    for &isl in islands {
        let sdf = signed_distance(isl, w);
        if sdf > best_sdf {
            best_sdf = sdf;
            best = Some(isl);
        }
    }
    if best_sdf > 0.0 {
        best
    } else {
        None
    }
}

fn align_to_step(value: i32, step: i32) -> i32 {
    if step <= 1 {
        return value;
    }
    let mut r = value % step;
    if r < 0 {
        r += step;
    }
    if r == 0 {
        value
    } else {
        value + (step - r)
    }
}

fn rotate_local(p: [i32; 3], rot: i32) -> [i32; 3] {
    match ((rot % 4) + 4) % 4 {
        1 => [p[2], p[1], -p[0]],
        2 => [-p[0], p[1], -p[2]],
        3 => [-p[2], p[1], p[0]],
        _ => p,
    }
}

/// `TryGetSurfaceWXZ`: highest solid block with air above, scanning down from Height-2.
fn surface_y(types: &[u8], lx: usize, lz: usize) -> Option<i32> {
    for y in (0..=HEIGHT - 2).rev() {
        let b = types[index_of(lx, y, lz)];
        if b == 0 {
            continue;
        }
        let a = types[index_of(lx, y + 1, lz)];
        if is_solid(b) && !is_solid(a) {
            return Some(y as i32);
        }
    }
    None
}

fn resolve_y_offset(p: &BsProto, wx: i32, wy: i32, wz: i32, world_seed: i32) -> i32 {
    let (mut min, mut max) = (p.y_offset_min, p.y_offset_max);
    if max < min {
        std::mem::swap(&mut min, &mut max);
    }
    if min == max {
        return min;
    }
    let pid = stable_hash(&p.id);
    let h = hash3(wx, wy, wz, world_seed ^ pid);
    let span = max - min + 1;
    min + (h.abs() % span)
}

fn rotation_options(mask: i32) -> Vec<i32> {
    let mut v = Vec::new();
    for (bit, rot) in [(1, 0), (2, 1), (4, 2), (8, 3)] {
        if mask & bit != 0 {
            v.push(rot);
        }
    }
    v
}

fn resolve_rotation(p: &BsProto, wx: i32, wy: i32, wz: i32, world_seed: i32) -> i32 {
    let opts = rotation_options(p.rotation_mask);
    match opts.len() {
        0 => 0,
        1 => opts[0],
        n => {
            let pid = stable_hash(&p.id);
            let h = hash3(wz, wy, wx, world_seed ^ pid.wrapping_mul(73856093));
            opts[(h.abs() as usize) % n]
        }
    }
}

fn fits_inside(p: &BsProto, anchor: [i32; 3], base_x: i32, base_z: i32, rot: i32) -> bool {
    for b in &p.blocks {
        if b[3] == 0 {
            continue;
        }
        let lp = rotate_local([b[0], b[1], b[2]], rot);
        let wy = anchor[1] + lp[1];
        if wy < 0 || wy >= HEIGHT as i32 {
            return false;
        }
        let lx = anchor[0] + lp[0] - base_x;
        let lz = anchor[2] + lp[2] - base_z;
        if lx < 0 || lx >= WIDTH as i32 || lz < 0 || lz >= DEPTH as i32 {
            return false;
        }
    }
    true
}

fn place_blocks(types: &mut [u8], p: &BsProto, anchor: [i32; 3], base_x: i32, base_z: i32, rot: i32) {
    for b in &p.blocks {
        if b[3] == 0 {
            continue;
        }
        let lp = rotate_local([b[0], b[1], b[2]], rot);
        let wx = anchor[0] + lp[0];
        let wy = anchor[1] + lp[1];
        let wz = anchor[2] + lp[2];
        if wy < 0 || wy >= HEIGHT as i32 {
            continue;
        }
        let lx = wx - base_x;
        let lz = wz - base_z;
        if lx < 0 || lx >= WIDTH as i32 || lz < 0 || lz >= DEPTH as i32 {
            continue;
        }
        let i = index_of(lx as usize, wy as usize, lz as usize);
        if p.replace_only_air && types[i] != 0 {
            continue;
        }
        types[i] = b[3] as u8;
    }
}

/// `ApplyToChunkBudgeted` for one chunk (cx, cz) whose islands are `islands` (non-empty).
/// `types` is the chunk's block array in `index_of` layout; it is modified in place.
pub fn apply_to_chunk(types: &mut [u8], islands: &[&Island], cx: i32, cz: i32, world_seed: i32) {
    if islands.is_empty() {
        return;
    }
    let base_x = cx * WIDTH as i32;
    let base_z = cz * DEPTH as i32;
    let (min_x, max_x) = (base_x, base_x + WIDTH as i32 - 1);
    let (min_z, max_z) = (base_z, base_z + DEPTH as i32 - 1);
    for p in protos() {
        if p.blocks.is_empty() {
            continue;
        }
        let bmin = p.bounds_min;
        // BoundsInt.max = position + size - 1
        let bmax = [
            bmin[0] + p.bounds_size[0] - 1,
            bmin[1] + p.bounds_size[1] - 1,
            bmin[2] + p.bounds_size[2] - 1,
        ];
        let step = p.grid_step.max(1);
        let (mut ax_min, mut ax_max, mut az_min, mut az_max) = (min_x, max_x, min_z, max_z);
        if p.require_inside_chunk {
            ax_min = ax_min.max(min_x - bmin[0]);
            ax_max = ax_max.min(max_x - bmax[0]);
            az_min = az_min.max(min_z - bmin[2]);
            az_max = az_max.min(max_z - bmax[2]);
            if ax_min > ax_max || az_min > az_max {
                continue;
            }
        }
        let start_x = align_to_step(ax_min, step);
        let start_z = align_to_step(az_min, step);
        let noise_seed = world_seed.wrapping_add(p.seed_offset);
        let mut placed = 0;
        let mut done = false;
        let mut wx = start_x;
        while wx <= ax_max && !done {
            let mut wz = start_z;
            while wz <= az_max {
                let (lx, lz) = ((wx - base_x) as usize, (wz - base_z) as usize);
                let wy = match surface_y(types, lx, lz) {
                    Some(y) => y,
                    None => {
                        wz += step;
                        continue;
                    }
                };
                let isl = match pick_island(islands, [wx as f32 + 0.5, wy as f32 + 0.5, wz as f32 + 0.5]) {
                    Some(i) => i,
                    None => {
                        wz += step;
                        continue;
                    }
                };
                let biome = isl.biome;
                if !p.allowed_biomes.is_empty() && !p.allowed_biomes.contains(&biome) {
                    wz += step;
                    continue;
                }
                let n = open_simplex2_3d(noise_seed, p.frequency, wx as f32, wy as f32, wz as f32);
                let n01 = 0.5f32 * (n + 1.0);
                if n01 < p.threshold {
                    wz += step;
                    continue;
                }
                if p.spawn_chance < 1.0 {
                    let pid = stable_hash(&p.id);
                    let h = hash3(wx, wy, wz, world_seed ^ pid);
                    let roll = (h & 0x7FFF_FFFF) as f32 / i32::MAX as f32;
                    if roll >= p.spawn_chance.clamp(0.0, 1.0) {
                        wz += step;
                        continue;
                    }
                }
                let y_off = resolve_y_offset(p, wx, wy, wz, world_seed);
                let rot = resolve_rotation(p, wx, wy, wz, world_seed);
                let anchor = [wx, wy + 1 + y_off, wz];
                if p.require_inside_chunk && !fits_inside(p, anchor, base_x, base_z, rot) {
                    wz += step;
                    continue;
                }
                place_blocks(types, p, anchor, base_x, base_z, rot);
                placed += 1;
                if p.max_per_chunk > 0 && placed >= p.max_per_chunk {
                    done = true;
                    break;
                }
                wz += step;
            }
            if done {
                break;
            }
            wx += step;
        }
    }
}
