//! WorldGenerator.GenerateFromTexture + IslandManager (chunk -> islands lookup).
use crate::biomes::*;
use crate::island::{create_island, Island};
use serde::Deserialize;
use std::collections::HashMap;

#[derive(Deserialize, Clone, Debug)]
pub struct WorldGenConfig {
    #[serde(rename = "pixelSpacing")]
    pub pixel_spacing: f64,
    #[serde(rename = "centerOnOrigin")]
    pub center_on_origin: bool,
    #[serde(rename = "alphaCutoff")]
    pub alpha_cutoff: f64,
    #[serde(rename = "treatBlackAsEmpty")]
    pub treat_black_as_empty: bool,
    #[serde(rename = "pixelStride")]
    pub pixel_stride: i32,
}

impl WorldGenConfig {
    pub fn load(path: &std::path::Path) -> Self {
        let text = std::fs::read_to_string(path).expect("worldgen.json");
        serde_json::from_str(&text).expect("parse worldgen.json")
    }
}

fn salt(x: i32, y: i32) -> i32 {
    let mut h: u32 = 2166136261;
    h = (h ^ (x.wrapping_mul(73856093) as u32)).wrapping_mul(16777619);
    h = (h ^ (y.wrapping_mul(19349663) as u32)).wrapping_mul(16777619);
    (h & 0x7FFFFFFF) as i32
}

/// WorldGenerator.GenerateFromTexture (register = true -> islands returned in creation order).
pub fn generate_islands(cfg: &WorldGenConfig, db: &BiomeDatabase, pixels: &[Color32], w: i32, h: i32, world_seed: i32) -> Vec<Island> {
    let cx = w / 2;
    let cz = h / 2;
    let a_cut = {
        let v = cfg.alpha_cutoff as f32;
        let c = if v < 0.0 { 0.0 } else if v > 1.0 { 1.0 } else { v };
        ((c * 255.0) as f64).round_ties_even() as i32 as u8
    };
    let spacing = {
        let s = cfg.pixel_spacing as f32;
        if s > 1.0 { s } else { 1.0 }
    };
    let step = cfg.pixel_stride.max(1);

    let mut islands = Vec::new();
    let mut y = 0;
    while y < h {
        let mut x = 0;
        while x < w {
            let c = pixels[(y * w + x) as usize];
            let skip = c.a <= a_cut || (cfg.treat_black_as_empty && c.r < 8 && c.g < 8 && c.b < 8);
            if !skip {
                let biome = db.from_color(c, BIOME_PLAINS);

                let wx = if cfg.center_on_origin { (x - cx) as f32 * spacing } else { x as f32 * spacing };
                let wz = if cfg.center_on_origin { (y - cz) as f32 * spacing } else { y as f32 * spacing };

                let size01 = {
                    let v = c.a as f32 / 255.0;
                    if v < 0.0 { 0.0 } else if v > 1.0 { 1.0 } else { v }
                };
                let s = salt(x, y);
                islands.push(create_island(db, biome, world_seed, wx + 0.0, wz + 0.0, s, size01));
            }
            x += step;
        }
        y += step;
    }
    islands
}

/// IslandManager chunk lookup with a coarse spatial index; results are identical to a linear scan in creation order.
pub struct IslandIndex {
    pub islands: Vec<Island>,
    cells: HashMap<(i32, i32), Vec<u32>>,
}

const CELL_CHUNKS: i32 = 8;

impl IslandIndex {
    pub fn new(islands: Vec<Island>) -> Self {
        let cell_size = (CELL_CHUNKS * 16) as f32;
        let mut cells: HashMap<(i32, i32), Vec<u32>> = HashMap::new();
        for (i, isl) in islands.iter().enumerate() {
            let ex = isl.max_radius * isl.scale[0].abs();
            let ez = isl.max_radius * isl.scale[2].abs();
            let cx0 = ((isl.center[0] - ex) / cell_size).floor() as i32 - 1;
            let cx1 = ((isl.center[0] + ex) / cell_size).floor() as i32 + 1;
            let cz0 = ((isl.center[2] - ez) / cell_size).floor() as i32 - 1;
            let cz1 = ((isl.center[2] + ez) / cell_size).floor() as i32 + 1;
            for cz in cz0..=cz1 {
                for cx in cx0..=cx1 {
                    cells.entry((cx, cz)).or_default().push(i as u32);
                }
            }
        }
        IslandIndex { islands, cells }
    }

    /// Indices (creation order) of islands containing the chunk.
    pub fn for_chunk(&self, cx: i32, cz: i32, out: &mut Vec<u32>) {
        out.clear();
        if let Some(cell) = self.cells.get(&(cx.div_euclid(CELL_CHUNKS), cz.div_euclid(CELL_CHUNKS))) {
            for &i in cell {
                if self.islands[i as usize].contains_chunk(cx, cz) {
                    out.push(i);
                }
            }
        }
    }
}
