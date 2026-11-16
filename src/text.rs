//! Screen-space text: rasterises lines of text with the game's own font (Fixedsys.ttf from
//! Assets/Project/Art/Fonts) into one RGBA bitmap. White glyphs with a black 1-px drop shadow.
//! Pure CPU logic; the renderer uploads the bitmap once and draws it as an overlay quad.

use fontdue::Font;

/// RGBA8 image, straight (non-premultiplied) alpha.
pub struct TextBitmap {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Loads a font from raw TTF/OTF bytes.
pub fn load_font(bytes: &[u8]) -> Result<Font, String> {
    Font::from_bytes(bytes, fontdue::FontSettings::default()).map_err(|e| e.to_string())
}

/// Lays out `lines` top-to-bottom, left aligned, at pixel size `px`, with `pad` px margin.
/// Glyphs that the font lacks are drawn by fontdue as its `.notdef` box, so check coverage first.
pub fn rasterize_lines(font: &Font, px: f32, lines: &[&str], pad: u32) -> TextBitmap {
    let line_h = px.ceil() as i32 + 2;
    let ascent = font
        .horizontal_line_metrics(px)
        .map(|m| m.ascent)
        .unwrap_or(px * 0.8)
        .ceil() as i32;

    // (x, top-of-line, metrics, coverage bitmap)
    let mut glyphs: Vec<(i32, i32, fontdue::Metrics, Vec<u8>)> = Vec::new();
    let mut max_w = 0i32;
    for (li, line) in lines.iter().enumerate() {
        let mut x = 0f32;
        for ch in line.chars() {
            let (m, bmp) = font.rasterize(ch, px);
            glyphs.push((x.round() as i32, li as i32 * line_h, m, bmp));
            x += m.advance_width;
        }
        max_w = max_w.max(x.ceil() as i32);
    }

    let pad = pad as i32;
    let w = (max_w + pad * 2).max(1);
    let h = (lines.len() as i32 * line_h + pad * 2).max(1);
    let n = (w * h) as usize;
    let mut text_a = vec![0u8; n];
    let mut shadow_a = vec![0u8; n];

    for (x, top, m, bmp) in &glyphs {
        // fontdue: ymin is the bottom of the glyph relative to the baseline (y grows up)
        let gx = pad + x + m.xmin;
        let gy = pad + top + ascent - (m.height as i32 + m.ymin);
        for row in 0..m.height as i32 {
            for col in 0..m.width as i32 {
                let a = bmp[(row * m.width as i32 + col) as usize];
                if a == 0 {
                    continue;
                }
                let (tx, ty) = (gx + col, gy + row);
                if tx < 0 || ty < 0 || tx >= w || ty >= h {
                    continue;
                }
                let i = (ty * w + tx) as usize;
                text_a[i] = text_a[i].max(a);
                // shadow sits one pixel right and one pixel down
                let (sx, sy) = (tx + 1, ty + 1);
                if sx < w && sy < h {
                    let j = (sy * w + sx) as usize;
                    shadow_a[j] = shadow_a[j].max(a);
                }
            }
        }
    }

    let mut rgba = vec![0u8; n * 4];
    for i in 0..n {
        let (c, a) = if text_a[i] > 0 {
            (255u8, text_a[i])
        } else if shadow_a[i] > 0 {
            (0u8, shadow_a[i])
        } else {
            continue;
        };
        rgba[i * 4] = c;
        rgba[i * 4 + 1] = c;
        rgba[i * 4 + 2] = c;
        rgba[i * 4 + 3] = a;
    }
    TextBitmap { width: w as u32, height: h as u32, rgba }
}

/// True when the font has a real glyph (not `.notdef`, index 0) for every non-space character.
pub fn covers(font: &Font, text: &str) -> Vec<char> {
    text.chars()
        .filter(|c| !c.is_whitespace() && font.lookup_glyph_index(*c) == 0)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn font() -> Font {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/Fixedsys.ttf");
        load_font(&std::fs::read(path).expect("assets/Fixedsys.ttf")).expect("parse font")
    }

    #[test]
    fn russian_text_is_covered_by_game_font() {
        let f = font();
        let missing = covers(&f, "Островов WASD Пробел Esc");
        assert!(missing.is_empty(), "glyphs missing from Fixedsys: {missing:?}");
    }

    #[test]
    fn bitmap_size_follows_lines() {
        let f = font();
        let b = rasterize_lines(&f, 16.0, &["ab", "cd"], 4);
        assert!(b.width >= 8 + 2 * 4);
        assert_eq!(b.rgba.len(), (b.width * b.height * 4) as usize);
        assert!(b.rgba.chunks(4).any(|p| p[3] > 0), "no ink drawn");
    }
}
