//! Deterministic tree placement: a port of `EcsTreeWorldBridge` (GenerateChunk, CollectCandidates,
//! BuildChunkSurfaceData, DeduplicateCandidates, DeterministicShuffleByChunkAndProto, ResolveRotation,
//! ResolveScale, ComputeTreeId) from the original game. Pure logic: no rendering, no saves.
//!
//! Not ported yet (they change the result only when the game has these objects nearby):
//! StructureManager occupancy (`IsOccupiedAt`), saved-tree records, tree hit points (durability).
use crate::blocks::is_solid;
use crate::chunk::{index_of, DEPTH, HEIGHT, WIDTH};
use crate::fnl::open_simplex2_3d;
use crate::store::World;
use serde::Deserialize;
use std::collections::HashSet;

/// `Mathf.Rad2Deg`.
const RAD2DEG: f32 = 57.29578;

/// One prototype from `data/flora_protos.json` (exported from `StructuresDatabase`).
#[derive(Deserialize, Clone, Debug)]
pub struct FloraProto {
    pub id: String,
    pub kind: String,
    pub noise_seed: i32,
    pub noise_freq: f32,
    pub noise_threshold: f32,
    pub noise_octaves: i32,
    pub height01: [f32; 2],
    pub spawn_chance: f32,
    pub grid_step: f32,
    pub allowed_top: Vec<u8>,
    pub max_slope: f32,
    pub allowed_biomes: Vec<i32>,
    pub uniform_scale: [f32; 2],
    pub tree_type: i32,
    pub variant_index: i32,
    pub max_per_chunk: i32,
    #[serde(default = "no_variant")]
    pub ore_variant: i32,
    #[serde(default = "no_variant")]
    pub mushroom_variant: i32,
    #[serde(default = "no_variant")]
    pub bones_variant: i32,
    /// proto.id.GetHashCode() as printed by the original game (ClaudeFloraDump, P lines).
    pub code_hash: i32,
}

fn no_variant() -> i32 {
    0
}

/// Parses every prototype (trees, cacti, ores, mushrooms, bones, potatoes, grass).
pub fn load_all_protos(json: &str) -> Vec<FloraProto> {
    #[derive(Deserialize)]
    struct File {
        protos: Vec<FloraProto>,
    }
    let f: File = serde_json::from_str(json).expect("flora_protos.json");
    f.protos
}
/// Parses the prototype list and keeps only the ECS tree kinds (`TreeScript` / `CactusScript`).
pub fn load_tree_protos(json: &str) -> Vec<FloraProto> {
    #[derive(Deserialize)]
    struct File {
        protos: Vec<FloraProto>,
    }
    let f: File = serde_json::from_str(json).expect("flora_protos.json");
    f.protos.into_iter().filter(|p| p.kind == "tree" || p.kind == "cactus").collect()
}

/// A tree that the game would spawn in a chunk (`TrySpawnStructure` arguments and result).
#[derive(Clone, Debug, PartialEq)]
pub struct TreeSpawn {
    pub proto_index: usize,
    pub variant: i32,
    pub pos: [f32; 3],
    pub rot_y: f32,
    pub scale: f32,
    pub tree_id: u64,
    /// 	reeData.stats.durability (alive state) of the tree variant.
    pub hp: i32,
}

/// `TreesDatabase.trees[type].variants[variant].stats.durability` (exported from the game asset).
const DURABILITY: [&[i32]; 7] = [
    &[40, 30, 50, 50],
    &[40, 30, 50, 50],
    &[40, 30, 50, 50],
    &[40],
    &[180, 150, 110],
    &[50, 40, 30],
    &[50, 40, 30],
];

/// Alive hit points of a tree variant: `Mathf.Max(1, durability)`.
pub fn tree_hp(tree_type: i32, variant: i32) -> i32 {
    let d = DURABILITY
        .get(tree_type.max(0) as usize)
        .and_then(|v| v.get(variant.max(0) as usize))
        .copied()
        .unwrap_or(1);
    d.max(1)
}
/// `Hash3` from EcsTreeWorldBridge (FNV-1a style, non-negative result).
pub fn hash3(x: i32, y: i32, z: i32, seed: i32) -> i32 {
    let mut h: u32 = 2166136261;
    h = (h ^ (x.wrapping_mul(73856093) as u32)).wrapping_mul(16777619);
    h = (h ^ (y.wrapping_mul(19349663) as u32)).wrapping_mul(16777619);
    h = (h ^ (z.wrapping_mul(83492791) as u32)).wrapping_mul(16777619);
    h ^= seed as u32;
    (h & 0x7FFF_FFFF) as i32
}

/// `string.GetHashCode()` as the original runtime computes it (.NET Framework algorithm, two chars per step).
pub fn string_hash_code(s: &str) -> i32 {
    let c: Vec<u16> = s.encode_utf16().collect();
    let at = |i: usize| -> i32 { if i < c.len() { c[i] as i32 } else { 0 } };
    let mut num: i32 = 352654597;
    let mut num2: i32 = num;
    let mut i = c.len() as i64;
    let mut p = 0usize;
    while i > 2 {
        let w0 = at(p) | (at(p + 1) << 16);
        let w1 = at(p + 2) | (at(p + 3) << 16);
        num = (num << 5).wrapping_add(num).wrapping_add(num >> 27) ^ w0;
        num2 = (num2 << 5).wrapping_add(num2).wrapping_add(num2 >> 27) ^ w1;
        p += 4;
        i -= 4;
    }
    if i > 0 {
        let w0 = at(p) | (at(p + 1) << 16);
        num = (num << 5).wrapping_add(num).wrapping_add(num >> 27) ^ w0;
    }
    num.wrapping_add(num2.wrapping_mul(1566083941))
}

/// `mixSeed` of `GetOrCreateRuntime`.
pub fn mix_seed(world_seed: i32, code_hash: i32, variant: i32) -> i32 {
    world_seed ^ code_hash.wrapping_mul(73856093) ^ variant.wrapping_mul(19349663)
}

pub struct Surface {
    pub(crate) valid: [bool; WIDTH * DEPTH],
    pub(crate) heights: [i32; WIDTH * DEPTH],
    pub(crate) tops: [u8; WIDTH * DEPTH],
    pub(crate) slopes: [f32; WIDTH * DEPTH],
}

#[inline]
pub(crate) fn sidx(lx: usize, lz: usize) -> usize {
    lz * WIDTH + lx
}

/// `BuildChunkSurfaceData`: top solid block of every column and the slope in degrees.
pub fn build_surface(types: &[u8]) -> Surface {
    let mut s = Surface {
        valid: [false; WIDTH * DEPTH],
        heights: [0; WIDTH * DEPTH],
        tops: [0; WIDTH * DEPTH],
        slopes: [0.0; WIDTH * DEPTH],
    };
    for lz in 0..DEPTH {
        for lx in 0..WIDTH {
            // TryGetSurfaceCell: scan down from Height-2; a solid block with a non-solid block above it
            for y in (0..=HEIGHT - 2).rev() {
                let b = types[index_of(lx, y, lz)];
                if b == 0 {
                    continue;
                }
                let a = types[index_of(lx, y + 1, lz)];
                if !is_solid(b) || is_solid(a) {
                    continue;
                }
                let i = sidx(lx, lz);
                s.valid[i] = true;
                s.heights[i] = y as i32;
                s.tops[i] = b;
                break;
            }
        }
    }
    for lz in 0..DEPTH {
        for lx in 0..WIDTH {
            let i = sidx(lx, lz);
            if !s.valid[i] || lx == 0 || lx >= WIDTH - 1 || lz == 0 || lz >= DEPTH - 1 {
                s.slopes[i] = 90.0;
                continue;
            }
            let (r, l, f, b) = (sidx(lx + 1, lz), sidx(lx - 1, lz), sidx(lx, lz + 1), sidx(lx, lz - 1));
            if !s.valid[r] || !s.valid[l] || !s.valid[f] || !s.valid[b] {
                s.slopes[i] = 90.0;
                continue;
            }
            let dx = 0.5f32 * (s.heights[r] - s.heights[l]).abs() as f32;
            let dz = 0.5f32 * (s.heights[f] - s.heights[b]).abs() as f32;
            // Mathf.Atan(float) = (float)Math.Atan(double)
            let at = ((dx * dx + dz * dz).sqrt() as f64).atan() as f32;
            s.slopes[i] = at * RAD2DEG;
        }
    }
    s
}

/// `HeightFromBottom01` (island-relative height in [0, 1]).
pub(crate) fn height_from_bottom01(isl: &crate::island::Island, p: [f32; 3]) -> f32 {
    let py = (p[1] - isl.center[1]) / isl.scale[1];
    let r = isl.radius;
    clamp01((py + r) / (2.0 * r.max(1e-4)))
}

#[inline]
pub(crate) fn clamp01(v: f32) -> f32 {
    if v < 0.0 {
        0.0
    } else if v > 1.0 {
        1.0
    } else {
        v
    }
}

/// `OwnedByChunk`: a grid cell belongs to the chunk that contains its centre.
pub(crate) fn owned_by_chunk(cx: i32, cz: i32, wx: f32, wz: f32, cell: f32) -> bool {
    let gx = (wx / cell).floor() as i32;
    let gz = (wz / cell).floor() as i32;
    let cxw = (gx as f32 + 0.5) * cell;
    let czw = (gz as f32 + 0.5) * cell;
    let owner_x = (cxw / WIDTH as f32).floor() as i32;
    let owner_z = (czw / DEPTH as f32).floor() as i32;
    owner_x == cx && owner_z == cz
}

/// `CollectCandidates` for one island and one prototype.
pub fn collect_candidates(
    isl: &crate::island::Island,
    cx: i32,
    cz: i32,
    surface: &Surface,
    proto: &FloraProto,
    noise_seed: i32,
    mix: i32,
    out: &mut Vec<[f32; 3]>,
) {
    let base_x = cx * WIDTH as i32;
    let base_z = cz * DEPTH as i32;
    let step = proto.grid_step.max(1.0);
    let mut lx = 0.5f32;
    while lx < WIDTH as f32 {
        let ilx = lx.floor() as i32;
        let wx = base_x + ilx;
        let mut lz = 0.5f32;
        while lz < DEPTH as f32 {
            let ilz = lz.floor() as i32;
            let wz = base_z + ilz;
            if owned_by_chunk(cx, cz, wx as f32 + 0.5, wz as f32 + 0.5, step) {
                let i = sidx(ilx as usize, ilz as usize);
                if surface.valid[i] {
                    let wy = surface.heights[i];
                    let top = surface.tops[i];
                    let top_ok = proto.allowed_top.is_empty() || proto.allowed_top.contains(&top);
                    if top_ok {
                        let center = [wx as f32 + 0.5, wy as f32 + 0.5, wz as f32 + 0.5];
                        let h01 = height_from_bottom01(isl, center);
                        let h_ok = h01 >= proto.height01[0] && h01 <= proto.height01[1];
                        let slope_ok = !(proto.max_slope < 60.0 && surface.slopes[i] > proto.max_slope);
                        if h_ok && slope_ok {
                            let n = open_simplex2_3d(noise_seed, proto.noise_freq, wx as f32, wy as f32, wz as f32);
                            let n01 = 0.5f32 * (n + 1.0);
                            if n01 >= proto.noise_threshold {
                                let h = hash3(wx, wy, wz, mix);
                                let roll = (h & 0x7FFF_FFFF) as f32 / i32::MAX as f32;
                                if roll < clamp01(proto.spawn_chance) {
                                    out.push([wx as f32 + 0.5, wy as f32 + 1.0, wz as f32 + 0.5]);
                                }
                            }
                        }
                    }
                }
            }
            lz += step;
        }
        lx += step;
    }
}

/// `DeduplicateCandidates`: keeps the first candidate per integer cell.
pub fn dedupe(list: &mut Vec<[f32; 3]>) {
    let mut seen: HashSet<(i32, i32, i32)> = HashSet::new();
    list.retain(|p| {
        let key = (p[0].floor() as i32, p[1].floor() as i32, p[2].floor() as i32);
        seen.insert(key)
    });
}

/// `DeterministicShuffleByChunkAndProto`.
pub fn shuffle(list: &mut [[f32; 3]], world_seed: i32, pid: i32, cx: i32, cz: i32) {
    let mut s = hash3(cx, 0, cz, world_seed ^ pid);
    let n = list.len();
    if n < 2 {
        return;
    }
    for i in (1..n).rev() {
        s = s.wrapping_mul(1664525).wrapping_add(1013904223);
        let j = ((s as u32) % ((i + 1) as u32)) as usize;
        list.swap(i, j);
    }
}

/// `ResolveRotation`: 0, 90, 180 or 270 degrees.
pub fn resolve_rotation(pos: [f32; 3], world_seed: i32) -> f32 {
    let rot = (hash3(pos[0].floor() as i32, pos[1].floor() as i32, pos[2].floor() as i32, world_seed) >> 3) & 3;
    rot as f32 * 90.0
}

/// `ResolveScale`.
pub fn resolve_scale(proto: &FloraProto, pos: [f32; 3], rot_y: f32, world_seed: i32) -> f32 {
    if proto.uniform_scale[0] == 0.0 && proto.uniform_scale[1] == 0.0 {
        return 1.0;
    }
    // Mathf.RoundToInt rounds half to even
    let rot = ((rot_y / 90.0) as f64).round_ties_even() as i32 & 3;
    let t = (hash3(rot, pos[0].floor() as i32, pos[2].floor() as i32, world_seed) & 0xFFFF) as f32 / 65535.0;
    let a = proto.uniform_scale[0];
    let b = proto.uniform_scale[1];
    (a + (b - a) * t).max(0.01)
}

/// `ComputeTreeId`: FNV-1a (64-bit) over the prototype id, world seed and the quantised position.
pub fn compute_tree_id(proto_id: &str, pos: [f32; 3], world_seed: i32) -> u64 {
    let save = [pos[0].floor(), (pos[1] + 0.5).floor(), pos[2].floor()];
    let mut h: u64 = 1469598103934665603;
    let mut mix = |v: u64| {
        h ^= v;
        h = h.wrapping_mul(1099511628211);
    };
    for c in proto_id.encode_utf16() {
        mix(c as u64);
    }
    mix(world_seed as u32 as u64);
    mix(save[0].round_ties_even() as i32 as u32 as u64);
    mix(save[1].round_ties_even() as i32 as u32 as u64);
    mix(save[2].round_ties_even() as i32 as u32 as u64);
    h
}

/// All trees the game spawns in chunk (cx, cz), in the order the game produces them
/// (`GenerateChunk`: per prototype, islands in index order, dedupe, shuffle, trim to `maxPerChunk`).
pub fn trees_for_chunk(world: &World, protos: &[FloraProto], occ: &mut crate::structures::Occupancy, cx: i32, cz: i32, world_seed: i32) -> Vec<TreeSpawn> {
    let chunk = match world.chunk(cx, cz) {
        Some(c) => c,
        None => return Vec::new(),
    };
    let mut idx = Vec::new();
    world.index.for_chunk(cx, cz, &mut idx);
    if idx.is_empty() {
        return Vec::new();
    }
    let surface = build_surface(&chunk.types);
    let mut out = Vec::new();
    for (pi, proto) in protos.iter().enumerate() {
        if proto.kind != "tree" && proto.kind != "cactus" {
            continue;
        }
        // ResolveVariant returns variant_index when it is >= 0 (true for every tree prototype)
        let variant = proto.variant_index.max(0);
        let mix = mix_seed(world_seed, proto.code_hash, variant);
        let noise_seed = world_seed.wrapping_add(proto.noise_seed);

        let mut all: Vec<[f32; 3]> = Vec::new();
        for &ii in &idx {
            let isl = &world.index.islands[ii as usize];
            if !proto.allowed_biomes.is_empty() && !proto.allowed_biomes.contains(&isl.biome) {
                continue;
            }
            collect_candidates(isl, cx, cz, &surface, proto, noise_seed, mix, &mut all);
        }
        if all.is_empty() {
            continue;
        }
        dedupe(&mut all);
        shuffle(&mut all, world_seed, proto.code_hash, cx, cz);
        if proto.max_per_chunk > 0 && all.len() > proto.max_per_chunk as usize {
            all.truncate(proto.max_per_chunk as usize);
        }
        for pos in all {
            // TrySpawnStructure: skipped when a structure occupies the column (trees never mark occupancy)
            if occ.is_occupied([pos[0], pos[1], pos[2]]) {
                continue;
            }
            // a placed tree occupies its cell for later structure and tree checks (verified against the game)
            occ.mark_tree(pos);
            let rot_y = resolve_rotation(pos, world_seed);
            let scale = resolve_scale(proto, pos, rot_y, world_seed);
            out.push(TreeSpawn {
                proto_index: pi,
                variant,
                pos,
                rot_y,
                scale,
                tree_id: compute_tree_id(&proto.id, pos, world_seed),
                hp: tree_hp(proto.tree_type, variant),
            });
        }
    }
    out
}

/// Debug helper: explains each check for one candidate column (wx, wz) of a prototype in chunk (cx, cz).
pub fn explain_candidate(world: &World, proto: &FloraProto, cx: i32, cz: i32, world_seed: i32, wx: i32, wz: i32) -> Vec<String> {
    let mut log = Vec::new();
    let chunk = match world.chunk(cx, cz) {
        Some(c) => c,
        None => return vec!["no chunk".into()],
    };
    let mut idx = Vec::new();
    world.index.for_chunk(cx, cz, &mut idx);
    let surface = build_surface(&chunk.types);
    let lx = (wx - cx * WIDTH as i32) as usize;
    let lz = (wz - cz * DEPTH as i32) as usize;
    let i = sidx(lx, lz);
    log.push(format!("local ({lx},{lz}) valid={} wy={} top={} slope={}", surface.valid[i], surface.heights[i], surface.tops[i], surface.slopes[i]));
    let step = proto.grid_step.max(1.0);
    log.push(format!("owned={}", owned_by_chunk(cx, cz, wx as f32 + 0.5, wz as f32 + 0.5, step)));
    let mix = mix_seed(world_seed, proto.code_hash, proto.variant_index.max(0));
    let noise_seed = world_seed.wrapping_add(proto.noise_seed);
    for &ii in &idx {
        let isl = &world.index.islands[ii as usize];
        let wy = surface.heights[i];
        let center = [wx as f32 + 0.5, wy as f32 + 0.5, wz as f32 + 0.5];
        let h01 = height_from_bottom01(isl, center);
        let n = open_simplex2_3d(noise_seed, proto.noise_freq, wx as f32, wy as f32, wz as f32);
        let n01 = 0.5f32 * (n + 1.0);
        let h = hash3(wx, wy, wz, mix);
        let roll = (h & 0x7FFF_FFFF) as f32 / i32::MAX as f32;
        log.push(format!("island biome={} h01={h01:.4} (need {:?}) n01={n01:.4} (thr {}) roll={roll:.4} (chance {}) biome_ok={}",
            isl.biome, proto.height01, proto.noise_threshold, proto.spawn_chance,
            proto.allowed_biomes.is_empty() || proto.allowed_biomes.contains(&isl.biome)));
    }
    log
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash3_is_non_negative() {
        for (x, y, z, s) in [(0, 0, 0, 0), (1, 2, 3, 4), (-5, 77, -1000, 424242)] {
            assert!(hash3(x, y, z, s) >= 0);
        }
    }

    #[test]
    fn mix_seed_uses_variant() {
        let a = mix_seed(1, 1234, 0);
        let b = mix_seed(1, 1234, 1);
        assert_ne!(a, b);
    }

    #[test]
    fn protos_load_and_filter() {
        let json = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/data/flora_protos.json")).unwrap();
        let p = load_tree_protos(&json);
        assert!(p.iter().all(|x| x.kind == "tree" || x.kind == "cactus"));
        assert!(p.iter().any(|x| x.id == "Oak 0"));
    }
}
