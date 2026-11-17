//! World + chunk cache shared between the game thread and the worker threads.
use crate::biomes::BiomeDatabase;
use crate::chunk::*;
use crate::island::Island;
use crate::mapgen::{generate_map, MapGenConfig};
use crate::world::{generate_islands, IslandIndex, WorldGenConfig};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

pub struct ChunkData {
    pub types: Vec<u8>,
    pub solid: bool,
}

pub struct World {
    pub seed: i32,
    pub index: IslandIndex,
    cache: Mutex<HashMap<(i32, i32), Option<Arc<ChunkData>>>>,
    /// block edits per chunk (local index -> type). Kept apart from the cache, so an evicted chunk regenerates
    /// with its edits (the original keeps them in its save file).
    edits: Mutex<HashMap<(i32, i32), HashMap<usize, u8>>>,
}

pub const MAP_SIZE: i32 = 256;

impl World {
    pub fn new(seed: i32, db: &BiomeDatabase, mg: &MapGenConfig, wg: &WorldGenConfig) -> Self {
        let pixels = generate_map(mg, db, seed, MAP_SIZE, MAP_SIZE);
        let islands = generate_islands(wg, db, &pixels, MAP_SIZE, MAP_SIZE, seed);
        World { seed, index: IslandIndex::new(islands), cache: Mutex::new(HashMap::new()), edits: Mutex::new(HashMap::new()) }
    }

    pub fn island_count(&self) -> usize {
        self.index.islands.len()
    }

    /// Chunk blocks (None if no island touches it, or the chunk has no solid block).
    pub fn chunk(&self, cx: i32, cz: i32) -> Option<Arc<ChunkData>> {
        if let Some(c) = self.cache.lock().unwrap().get(&(cx, cz)) {
            return c.clone();
        }
        let mut idx = Vec::new();
        self.index.for_chunk(cx, cz, &mut idx);
        let result = if idx.is_empty() {
            None
        } else {
            let refs: Vec<&Island> = idx.iter().map(|&i| &self.index.islands[i as usize]).collect();
            let mut types = vec![0u8; VOLUME];
            let mut scratch = ChunkScratch::new();
            generate_chunk(&refs, cx, cz, self.seed, &mut types, &mut scratch);
            // block structures (ruins, bridges ...) are written after the terrain, as in the game
            crate::block_structures::apply_to_chunk(&mut types, &refs, cx, cz, self.seed);
            if let Some(e) = self.edits.lock().unwrap().get(&(cx, cz)) {
                for (&i, &t) in e {
                    types[i] = t;
                }
            }
            let solid = types.iter().any(|&b| crate::blocks::is_solid(b));
            if solid { Some(Arc::new(ChunkData { types, solid })) } else { None }
        };
        self.cache.lock().unwrap().insert((cx, cz), result.clone());
        result
    }

    pub fn block(&self, x: i32, y: i32, z: i32) -> u8 {
        if y < 0 || y >= HEIGHT as i32 {
            return 0;
        }
        match self.chunk(x.div_euclid(16), z.div_euclid(16)) {
            Some(c) => c.types[index_of(x.rem_euclid(16) as usize, y as usize, z.rem_euclid(16) as usize)],
            None => 0,
        }
    }

    /// Replaces one block (a break or a placement). The chunk is copied and cached again; the result lists the
    /// chunks whose mesh changes: the chunk itself and the neighbours across a border it touches. Empty when the
    /// block is outside the world or its chunk holds no terrain.
    pub fn set_block(&self, x: i32, y: i32, z: i32, t: u8) -> Vec<(i32, i32)> {
        if y < 0 || y >= HEIGHT as i32 {
            return Vec::new();
        }
        let (cx, cz) = (x.div_euclid(16), z.div_euclid(16));
        let Some(c) = self.chunk(cx, cz) else { return Vec::new() };
        let (lx, lz) = (x.rem_euclid(16) as usize, z.rem_euclid(16) as usize);
        let index = index_of(lx, y as usize, lz);
        self.edits.lock().unwrap().entry((cx, cz)).or_default().insert(index, t);
        let mut types = c.types.clone();
        types[index] = t;
        let solid = types.iter().any(|&b| crate::blocks::is_solid(b));
        self.cache.lock().unwrap().insert((cx, cz), Some(Arc::new(ChunkData { types, solid })));
        let mut out = vec![(cx, cz)];
        if lx == 0 {
            out.push((cx - 1, cz));
        }
        if lx == 15 {
            out.push((cx + 1, cz));
        }
        if lz == 0 {
            out.push((cx, cz - 1));
        }
        if lz == 15 {
            out.push((cx, cz + 1));
        }
        out
    }

    pub fn forget_far(&self, cx: i32, cz: i32, radius: i32) {
        let mut g = self.cache.lock().unwrap();
        g.retain(|&(x, z), _| (x - cx).abs() <= radius && (z - cz).abs() <= radius);
    }

    /// Highest solid block at (x, z) or None.
    pub fn surface_y(&self, x: i32, z: i32) -> Option<i32> {
        for y in (0..HEIGHT as i32).rev() {
            if crate::blocks::is_solid(self.block(x, y, z)) {
                return Some(y);
            }
        }
        None
    }
}

#[cfg(test)]
mod edit_tests {
    use super::*;

    #[test]
    fn set_block_replaces_one_block_and_reports_the_border_neighbour() {
        let db: BiomeDatabase = serde_json::from_str(include_str!("../data/biomes.json")).unwrap();
        let mg: MapGenConfig = serde_json::from_str(include_str!("../data/mapgen.json")).unwrap();
        let wg: WorldGenConfig = serde_json::from_str(include_str!("../data/worldgen.json")).unwrap();
        let world = World::new(1907535860, &db, &mg, &wg);
        // a solid block on the central island (chunk 0,0), away from the chunk border
        let y = world.surface_y(8, 8).expect("island at the centre");
        let before = world.block(8, y, 8);
        assert!(crate::blocks::is_solid(before));
        assert_eq!(world.set_block(8, y, 8, 0), vec![(0, 0)]);
        assert_eq!(world.block(8, y, 8), 0);
        // the same chunk on its x = 0 border also changes the chunk to the west
        let y2 = world.surface_y(0, 8).expect("island at the border");
        let changed = world.set_block(0, y2, 8, 0);
        assert!(changed.contains(&(0, 0)) && changed.contains(&(-1, 0)), "{changed:?}");
    }
}

#[cfg(test)]
mod persist_tests {
    use super::*;

    #[test]
    fn an_edit_survives_the_chunk_being_evicted() {
        let db: BiomeDatabase = serde_json::from_str(include_str!("../data/biomes.json")).unwrap();
        let mg: MapGenConfig = serde_json::from_str(include_str!("../data/mapgen.json")).unwrap();
        let wg: WorldGenConfig = serde_json::from_str(include_str!("../data/worldgen.json")).unwrap();
        let world = World::new(1907535860, &db, &mg, &wg);
        let y = world.surface_y(8, 8).expect("island at the centre");
        assert!(crate::blocks::is_solid(world.block(8, y, 8)));
        world.set_block(8, y, 8, 0);
        world.forget_far(100, 100, 0);
        assert_eq!(world.block(8, y, 8), 0, "the broken block came back after the chunk was evicted");
    }
}

