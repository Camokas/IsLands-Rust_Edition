//! Biome database (exported from the Unity BiomeDatabaseAsset as JSON).
use serde::Deserialize;

#[derive(Deserialize, Clone, Copy, Debug, Default)]
pub struct Color32 {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

#[derive(Deserialize, Clone, Copy, Debug, Default)]
pub struct FloatRange {
    pub min: f64,
    pub max: f64,
}

#[derive(Deserialize, Clone, Copy, Debug, Default)]
pub struct IntRange {
    pub min: i32,
    pub max: i32,
}

#[derive(Deserialize, Clone, Copy, Debug, Default)]
pub struct V3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

#[derive(Deserialize, Clone, Copy, Debug, Default)]
pub struct V3Range {
    pub min: V3,
    pub max: V3,
}

#[derive(Deserialize, Clone, Copy, Debug, Default)]
pub struct NoiseSettingsRecipe {
    #[serde(rename = "seedOffset")]
    pub seed_offset: i32,
    pub frequency: FloatRange,
    pub octaves: IntRange,
}

#[derive(Deserialize, Clone, Copy, Debug, Default)]
pub struct HeightRange01 {
    pub min01: f64,
    pub max01: f64,
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct VBandRecipe {
    pub block: i32,
    pub core: HeightRange01,
    pub fade: HeightRange01,
    pub priority: i32,
    #[serde(rename = "capRule")]
    pub cap_rule: i32,
    pub warp: FloatRange,
    pub threshold: FloatRange,
    pub noise: NoiseSettingsRecipe,
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct IslandRecipe {
    pub radius: FloatRange,
    #[serde(rename = "radiusScale")]
    pub radius_scale: V3Range,
    #[serde(rename = "blendZone")]
    pub blend_zone: FloatRange,
    #[serde(rename = "shapeNoise")]
    pub shape_noise: NoiseSettingsRecipe,
    #[serde(rename = "shapeWarp")]
    pub shape_warp: FloatRange,
    #[serde(rename = "shapeThreshold")]
    pub shape_threshold: FloatRange,
    #[serde(rename = "vBands", default)]
    pub v_bands: Vec<VBandRecipe>,
    #[serde(rename = "mapColor", default)]
    pub map_color: Color32,
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct BiomeRecipeEntry {
    pub biome: i32,
    pub mixability: f64,
    #[serde(rename = "difficultyLevel")]
    pub difficulty_level: i32,
    #[serde(rename = "ringThickness")]
    pub ring_thickness: f64,
    pub recipe: IslandRecipe,
}

#[derive(Deserialize, Clone, Copy, Debug, Default)]
pub struct PaletteEntry {
    pub color: Color32,
    pub biome: i32,
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct BiomeDatabase {
    pub palette: Vec<PaletteEntry>,
    pub recipes: Vec<BiomeRecipeEntry>,
}

pub const BIOME_NONE: i32 = -1;
pub const BIOME_PLAINS: i32 = 0;

impl BiomeDatabase {
    pub fn load(path: &std::path::Path) -> Self {
        let text = std::fs::read_to_string(path).expect("biomes.json");
        serde_json::from_str(&text).expect("parse biomes.json")
    }

    pub fn entry(&self, biome: i32) -> Option<&BiomeRecipeEntry> {
        // _entriesCache[entry.biome] = entry : last entry wins
        self.recipes.iter().rev().find(|e| e.biome == biome)
    }

    /// BiomeDB.FromColor: exact palette match, else nearest by squared RGB distance.
    pub fn from_color(&self, c: Color32, fallback: i32) -> i32 {
        for p in &self.palette {
            // PaletteDict[p.color] = p.biome : last duplicate wins
            let _ = p;
        }
        let mut exact = None;
        for p in &self.palette {
            if p.color.r == c.r && p.color.g == c.g && p.color.b == c.b && p.color.a == c.a {
                exact = Some(p.biome);
            }
        }
        if let Some(b) = exact {
            return b;
        }
        if !self.palette.is_empty() {
            let mut best = i32::MAX;
            let mut best_id = fallback;
            for kv in &self.palette {
                let dr = kv.color.r as i32 - c.r as i32;
                let dg = kv.color.g as i32 - c.g as i32;
                let db = kv.color.b as i32 - c.b as i32;
                let d = dr * dr + dg * dg + db * db;
                if d < best {
                    best = d;
                    best_id = kv.biome;
                }
            }
            return best_id;
        }
        fallback
    }
}
