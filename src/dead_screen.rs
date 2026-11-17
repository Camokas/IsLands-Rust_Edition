//! Dead screen of the original (`Game.unity`: the `Dead` Canvas, overlay, sorting order 5).
//!
//! A white panel at alpha 42 (682.6 x 356.8 units, centred), the title "You are dead" (96.2 units, centred) and two
//! 268 x 78 buttons: Respawn centred 27 units below the middle and Exit 126 units below it. Buttons use the
//! standard colour tint: highlighted 0.96, pressed 0.78, disabled 0.78 at alpha 0.5. Positions are from the anchors
//! at the 1920x1080 reference; `k` is the canvas scale.
use crate::chat_view::{draw_text, fill, ChatBitmap, GlyphCache};
use crate::menu::{round_rect, Rect};
use fontdue::Font;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeadButton {
    Respawn,
    Exit,
}

/// Button tint state (`UnityEngine.UI.Selectable` colour block).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tint {
    Normal,
    Highlighted,
    Pressed,
    Disabled,
}

/// Rectangle of a button in window pixels (`win_w` x `win_h` window, canvas scale `k`).
pub fn button_rect(b: DeadButton, win_w: f32, win_h: f32, k: f32) -> Rect {
    let (w, h) = (268.0 * k, 78.0 * k);
    let dy = match b {
        DeadButton::Respawn => 27.0,
        DeadButton::Exit => 126.0,
    };
    Rect { x: win_w / 2.0 - w / 2.0, y: win_h / 2.0 + dy * k - h / 2.0, w, h }
}

/// The button under the pointer at (`x`, `y`) in window pixels.
pub fn hit(win_w: f32, win_h: f32, k: f32, x: f32, y: f32) -> Option<DeadButton> {
    [DeadButton::Respawn, DeadButton::Exit].into_iter().find(|&b| {
        let r = button_rect(b, win_w, win_h, k);
        x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h
    })
}

/// Full-window overlay of the dead screen.
pub fn build(font: &Font, cache: &mut GlyphCache, win_w: u32, win_h: u32, k: f32, hover: Option<DeadButton>, pressed: Option<DeadButton>, respawn_enabled: bool) -> ChatBitmap {
    let (w, h) = (win_w as usize, win_h as usize);
    let (wf, hf) = (win_w as f32, win_h as f32);
    let mut rgba = vec![0u8; w * h * 4];

    // Dead: Image (white, alpha 0.1647) of the panel
    let (pw, ph) = (682.6333 * k, 356.83173 * k);
    let panel = Rect { x: wf / 2.0 - pw / 2.0, y: hf / 2.0 - ph / 2.0, w: pw, h: ph };
    fill(&mut rgba, w, h, panel.x, panel.y, panel.x + panel.w, panel.y + panel.h, [255, 255, 255, 42]);

    // DeadText: stretched over the panel, 96.2 units, white, no auto-size. Its alignment is the converted
    // default (65535), read here as centred across and at the top, so the title sits above the buttons.
    let px = 96.2 * k;
    let text = "You are dead";
    let tw = cache.advance(font, text, px);
    draw_text(&mut rgba, w, h, font, cache, px, wf / 2.0 - tw / 2.0, panel.y, text, [255, 255, 255, 255]);

    for b in [DeadButton::Respawn, DeadButton::Exit] {
        let enabled = b != DeadButton::Respawn || respawn_enabled;
        let tint = if !enabled {
            Tint::Disabled
        } else if pressed == Some(b) {
            Tint::Pressed
        } else if hover == Some(b) {
            Tint::Highlighted
        } else {
            Tint::Normal
        };
        let r = button_rect(b, wf, hf, k);
        round_rect(&mut rgba, w, h, r, 8.0 * k, tint_color(tint));
        let (label, font_px) = match b {
            DeadButton::Respawn => ("Respawn", 55.0 * k),
            DeadButton::Exit => ("Exit", 55.0 * k),
        };
        let tw = cache.advance(font, label, font_px);
        let ascent = font.horizontal_line_metrics(font_px).map(|m| m.ascent - m.descent).unwrap_or(font_px);
        let top = r.y + (r.h - ascent) / 2.0;
        draw_text(&mut rgba, w, h, font, cache, font_px, r.x + (r.w - tw) / 2.0, top, label, [50, 50, 50, 255]);
    }
    ChatBitmap { width: win_w, height: win_h, rgba }
}

/// Colour of the button image for a tint (white times the colour block).
fn tint_color(t: Tint) -> [u8; 4] {
    match t {
        Tint::Normal => [255, 255, 255, 255],
        Tint::Highlighted => [245, 245, 245, 255],
        Tint::Pressed => [200, 200, 200, 255],
        Tint::Disabled => [199, 199, 199, 128],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buttons_sit_where_the_original_has_them() {
        // at the reference scale (k = 1, 1920x1080): Respawn centre 27 below the middle, Exit 126 below
        let r = button_rect(DeadButton::Respawn, 1920.0, 1080.0, 1.0);
        assert!((r.y + r.h / 2.0 - 567.0).abs() < 0.01);
        let e = button_rect(DeadButton::Exit, 1920.0, 1080.0, 1.0);
        assert!((e.y + e.h / 2.0 - 666.0).abs() < 0.01);
        assert!((r.w - 268.0).abs() < 0.01 && (r.h - 78.0).abs() < 0.01);
        // the Exit button box is 99 below the Respawn centre line (21 units between the two boxes)
        assert!((e.y - (r.y + r.h) - 21.0).abs() < 0.01);
    }

    #[test]
    fn hit_finds_the_button_under_the_pointer() {
        assert_eq!(hit(1920.0, 1080.0, 1.0, 960.0, 567.0), Some(DeadButton::Respawn));
        assert_eq!(hit(1920.0, 1080.0, 1.0, 960.0, 666.0), Some(DeadButton::Exit));
        assert_eq!(hit(1920.0, 1080.0, 1.0, 100.0, 100.0), None);
    }
}

#[cfg(test)]
mod dump {
    /// Writes the dead screen to the temp folder for a visual check (not run by default).
    #[test]
    #[ignore]
    fn dump_dead_png() {
        let font = crate::text::load_font(&std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/Fixedsys.ttf")).unwrap()).unwrap();
        let mut cache = crate::chat_view::GlyphCache::default();
        for (i, (hover, pressed, enabled)) in [(None, None, true), (Some(super::DeadButton::Respawn), None, true), (None, None, false)].into_iter().enumerate() {
            let mut bmp = super::build(&font, &mut cache, 1920, 1080, 1.0, hover, pressed, enabled);
            // composite over a green backdrop like the world behind the overlay
            for px in bmp.rgba.chunks_exact_mut(4) {
                let a = px[3] as u32;
                for (c, bg) in [(0, 100u32), (1, 140), (2, 90)] {
                    px[c] = ((px[c] as u32 * a + bg * (255 - a)) / 255) as u8;
                }
                px[3] = 255;
            }
            let path = std::env::temp_dir().join(format!("port_dead_{i}.png"));
            let file = std::fs::File::create(path).unwrap();
            let mut enc = png::Encoder::new(std::io::BufWriter::new(file), bmp.width, bmp.height);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            enc.write_header().unwrap().write_image_data(&bmp.rgba).unwrap();
        }
    }
}
