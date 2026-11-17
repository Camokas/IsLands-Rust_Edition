//! F1 info screen of the original (`GameInfoScript`, object `Info` in `Game.unity`): FPS now and average,
//! seed, block and real position, chunk and biomes of the chunk. White text, size 20 at the 1920 reference,
//! no background, top-left corner of the screen. Rows and text boxes are the prefab's positions.
use crate::chat_view::{draw_text, GlyphCache};
use fontdue::Font;

/// Text size at the reference (`fontSize = 20`).
const PX: f32 = 20.0;

/// Names of `BiomeId` (`BiomeDatabase.cs`).
pub fn biome_name(id: i32) -> &'static str {
    match id {
        0 => "Plains",
        1 => "Sandy",
        2 => "Taiga",
        3 => "Frozen",
        _ => "None",
    }
}

/// Values shown on the screen.
#[derive(Clone, Debug, PartialEq)]
pub struct InfoData {
    pub fps: i32,
    pub fps_avg: i32,
    pub seed: i32,
    /// `Vector3Int.CeilToInt(position)`
    pub block: [i32; 3],
    /// `Vector3.ToString()` of the position
    pub real: [f32; 3],
    /// chunk (x, z) as `ChunkManager.WorldToChunkCoord` gives it
    pub chunk: (i32, i32),
    /// biome names of the chunk's islands, or "none"
    pub biomes: String,
}

/// Each line: its top-left corner at the reference (x, y) and its text.
/// Positions come from the rows of the prefab: labels at the row's left edge, values at their boxes.
pub fn lines(d: &InfoData) -> Vec<(f32, f32, String)> {
    vec![
        (0.0, 0.0, "FPS".to_string()),
        (35.0, 0.0, d.fps.to_string()),
        (35.0, 20.0, d.fps_avg.to_string()),
        (0.0, 45.0, "Seed:".to_string()),
        (55.0, 45.0, d.seed.to_string()),
        (0.0, 70.0, "Pos:".to_string()),
        (40.0, 70.0, format!("({}, {}, {})", d.block[0], d.block[1], d.block[2])),
        (40.0, 90.0, format!("({:.1}, {:.1}, {:.1})", d.real[0], d.real[1], d.real[2])),
        (0.0, 115.0, "Chunk:".to_string()),
        (60.0, 115.0, format!("({},{})", d.chunk.0, d.chunk.1)),
        (0.0, 140.0, "ChunkBiomes:".to_string()),
        (120.0, 140.0, d.biomes.clone()),
    ]
}

/// Canvas size of the info text at `k` (window px per reference px): the text box of the screen.
pub fn bitmap_size(k: f32) -> (u32, u32) {
    ((560.0 * k).ceil() as u32, (160.0 * k).ceil() as u32)
}

/// Draws the screen into an RGBA bitmap of `bitmap_size(k)`; text is white, the background transparent.
pub fn build(d: &InfoData, font: &Font, cache: &mut GlyphCache, k: f32) -> (u32, u32, Vec<u8>) {
    let (w, h) = bitmap_size(k);
    let (wu, hu) = (w as usize, h as usize);
    let mut rgba = vec![0u8; wu * hu * 4];
    for (x, y, text) in lines(d) {
        draw_text(&mut rgba, wu, hu, font, cache, PX * k, x * k, y * k, &text, [255, 255, 255, 255]);
    }
    (w, h, rgba)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> InfoData {
        InfoData {
            fps: 100,
            fps_avg: 98,
            seed: 606,
            block: [12, 75, 8],
            real: [11.5, 74.0, 7.25],
            chunk: (0, 0),
            biomes: "Plains, Taiga".to_string(),
        }
    }

    #[test]
    fn values_use_the_original_formats() {
        let l = lines(&sample());
        let text: Vec<&str> = l.iter().map(|(_, _, t)| t.as_str()).collect();
        assert!(text.contains(&"(12, 75, 8)"));
        assert!(text.contains(&"(11.5, 74.0, 7.2)") || text.contains(&"(11.5, 74.0, 7.3)"));
        assert!(text.contains(&"(0,0)"));
        assert!(text.contains(&"Seed:"));
    }

    #[test]
    fn biome_names_match_the_enum() {
        assert_eq!(biome_name(0), "Plains");
        assert_eq!(biome_name(3), "Frozen");
        assert_eq!(biome_name(-1), "None");
    }
}
