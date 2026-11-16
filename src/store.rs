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
}

pub const MAP_SIZE: i32 = 256;

impl World {
    pub fn new(seed: i32, db: &BiomeDatabase, mg: &MapGenConfig, wg: &WorldGenConfig) -> Self {
        let pixels = generate_map(mg, db, seed, MAP_SIZE, MAP_SIZE);
        let islands = generate_islands(wg, db, &pixels, MAP_SIZE, MAP_SIZE, seed);
        World { seed, index: IslandIndex::new(islands), cache: Mutex::new(HashMap::new()) }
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
