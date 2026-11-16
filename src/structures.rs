//! Non-tree world structures of the original game: ores, mushrooms, animal bones and potato plants
//! placed by `StructureManager` (EnqueueForChunk + the spawn loop in Update), plus the occupancy
//! state that trees also respect (`StructureManager.IsOccupiedAt`).
//!
//! Processing order matches the reference dump: prototypes in database order, candidates popped from
//! the end of each list, a candidate is skipped when its column slot is used or its column is occupied.
use crate::flora::{build_surface, collect_candidates, dedupe, shuffle, FloraProto, Surface};
use crate::store::World;
use std::collections::{HashMap, HashSet};

/// Kinds spawned by `StructureManager` (trees and cacti are ECS trees, grass is the GPU grass system).
pub fn is_structure_kind(kind: &str) -> bool {
    matches!(kind, "ore" | "mushroom" | "bones" | "potato")
}

/// `StructureManager` occupancy: occupied blocks per column (y values) and used column slots.
#[derive(Default)]
pub struct Occupancy {
    columns: HashMap<(i32, i32), Vec<i32>>,
    slots: HashSet<(i32, i32)>,
}

impl Occupancy {
    pub fn new() -> Self {
        Self::default()
    }

    /// `IsOccupied(pos)`: any occupied block in the column with y in [floor(pos.y) - 2, floor(pos.y) + 2].
    pub fn is_occupied(&self, pos: [f32; 3]) -> bool {
        let (x, y, z) = (pos[0].floor() as i32, pos[1].floor() as i32, pos[2].floor() as i32);
        match self.columns.get(&(x, z)) {
            Some(ys) => ys.iter().any(|&yy| yy >= y - 2 && yy <= y + 2),
            None => false,
        }
    }

    fn slot_used(&self, pos: [f32; 3]) -> bool {
        self.slots.contains(&(pos[0].floor() as i32, pos[2].floor() as i32))
    }

    /// A placed tree occupies its quantised cell (column and height), but no structure slot.
    pub fn mark_tree(&mut self, pos: [f32; 3]) {
        let key = (pos[0].floor() as i32, (pos[1] + 0.5).floor() as i32, pos[2].floor() as i32);
        let ys = self.columns.entry((key.0, key.2)).or_default();
        if !ys.contains(&key.1) {
            ys.push(key.1);
        }
    }

    /// `MarkOccupied(pos)` (quantised y = floor(y + 0.5)) and `MarkSlotUsed(pos)`.
    fn mark(&mut self, pos: [f32; 3]) {
        let key = (pos[0].floor() as i32, (pos[1] + 0.5).floor() as i32, pos[2].floor() as i32);
        let ys = self.columns.entry((key.0, key.2)).or_default();
        if !ys.contains(&key.1) {
            ys.push(key.1);
        }
        self.slots.insert((pos[0].floor() as i32, pos[2].floor() as i32));
    }
}

/// One structure the game spawns in a chunk (`SpawnOne` / `SpawnInfo`).
#[derive(Clone, Debug, PartialEq)]
pub struct StructSpawn {
    pub proto_index: usize,
    /// `oreVariantIndex` / `mushroomVariantIndex` / `animalBonesVariantIndex`, -1 for potato plants.
    pub variant: i32,
    pub pos: [f32; 3],
    pub rot_y: f32,
    pub scale: f32,
}

/// Rotation of a spawned structure: `(Hash3(floor x, floor y, floor z, seed) >> 3) & 3` * 90.
/// Scale uses `(int)` truncation of x and z, unlike trees (which use floor).
fn structure_rot_scale(proto: &FloraProto, pos: [f32; 3], world_seed: i32) -> (f32, f32) {
    let rot = (crate::flora::hash3(pos[0].floor() as i32, pos[1].floor() as i32, pos[2].floor() as i32, world_seed) >> 3) & 3;
    let rot_y = rot as f32 * 90.0;
    let scale = if proto.uniform_scale[0] != 0.0 || proto.uniform_scale[1] != 0.0 {
        let t = (crate::flora::hash3(rot, pos[0] as i32, pos[2] as i32, world_seed) & 0xFFFF) as f32 / 65535.0;
        let a = proto.uniform_scale[0];
        let b = proto.uniform_scale[1];
        (a + (b - a) * t).max(0.01)
    } else {
        1.0
    };
    (rot_y, scale)
}

fn variant_of(proto: &FloraProto) -> i32 {
    match proto.kind.as_str() {
        "ore" => proto.ore_variant,
        "mushroom" => proto.mushroom_variant,
        "bones" => proto.bones_variant,
        _ => -1,
    }
}

/// Diagnostics: the queue of one prototype for a chunk (after candidates, dedupe, shuffle, trim).
pub fn queue_for_proto(world: &World, proto: &FloraProto, cx: i32, cz: i32, world_seed: i32) -> Vec<[f32; 3]> {
    let chunk = match world.chunk(cx, cz) {
        Some(c) => c,
        None => return Vec::new(),
    };
    let mut idx = Vec::new();
    world.index.for_chunk(cx, cz, &mut idx);
    let surface = build_surface(&chunk.types);
    let mix = crate::flora::mix_seed(world_seed, proto.code_hash, proto.variant_index);
    let noise_seed = world_seed.wrapping_add(proto.noise_seed);
    let mut all: Vec<[f32; 3]> = Vec::new();
    for &ii in &idx {
        let isl = &world.index.islands[ii as usize];
        if !proto.allowed_biomes.is_empty() && !proto.allowed_biomes.contains(&isl.biome) {
            continue;
        }
        collect_candidates(isl, cx, cz, &surface, proto, noise_seed, mix, &mut all);
    }
    dedupe(&mut all);
    shuffle(&mut all, world_seed, proto.code_hash, cx, cz);
    if proto.max_per_chunk > 0 && all.len() > proto.max_per_chunk as usize {
        all.truncate(proto.max_per_chunk as usize);
    }
    all
}
/// Everything `StructureManager` spawns for chunk (cx, cz), in spawn order. Updates `occ`.
pub fn structures_for_chunk(
    world: &World,
    protos: &[FloraProto],
    occ: &mut Occupancy,
    cx: i32,
    cz: i32,
    world_seed: i32,
) -> Vec<StructSpawn> {
    let chunk = match world.chunk(cx, cz) {
        Some(c) => c,
        None => return Vec::new(),
    };
    let mut idx = Vec::new();
    world.index.for_chunk(cx, cz, &mut idx);
    if idx.is_empty() {
        return Vec::new();
    }
    let surface: Surface = build_surface(&chunk.types);

    // EnqueueForChunk: candidates per prototype, dedupe, shuffle, trim
    let mut tasks: Vec<(usize, Vec<[f32; 3]>)> = Vec::new();
    for (pi, proto) in protos.iter().enumerate() {
        if !is_structure_kind(&proto.kind) {
            continue;
        }
        let mix = crate::flora::mix_seed(world_seed, proto.code_hash, proto.variant_index);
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
        tasks.push((pi, all));
    }

    // Update loop: pop from the end, skip used slots and occupied columns, spawn and mark
    let mut out = Vec::new();
    for (pi, mut positions) in tasks {
        while let Some(pos) = positions.pop() {
            if occ.slot_used(pos) || occ.is_occupied(pos) {
                continue;
            }
            let proto = &protos[pi];
            let (rot_y, scale) = structure_rot_scale(proto, pos, world_seed);
            out.push(StructSpawn { proto_index: pi, variant: variant_of(proto), pos, rot_y, scale });
            occ.mark(pos);
        }
    }
    out
}
