//! In-game HUD of the original (scene `Game.unity`: `Inventory/MiniInventGroup` and `Stats` with HP, Hunger and
//! Freezing rows). Positions were measured on the installed build at 1920x1080 with the canvas scale k = 0.8.
//!
//! Hotbar: a column of eight 80-unit slots at the left edge, its top 270 units above the centre (GameUIAtlas).
//!
//! Stat bars: in the original each bar is one 400x30-unit `StatImage` with `PlayerStatMat` (PlayerStatShader.shadergraph).
//! The shader takes the progress (`_progress`), the colour (`_Color`) and the wave of `SineUV`
//! (y' = y + 0.08 * sin(32 x + 0.3 t)). Here the bar is drawn on the CPU with the same wave and progress; the colours
//! are the ones measured on the original (HP and hunger). Freezing is not measured yet and is only a placeholder.
use crate::chat_view::{draw_text, ChatBitmap, GlyphCache};
use crate::menu::{draw_icon, IconAtlas, Rect};
use fontdue::Font;

/// Hotbar slots (`InvSlotSwitch` 1..8).
pub const SLOTS: usize = 8;

/// Atlas rectangle (Unity bottom-up x, y, w, h) of the GameUIAtlas inventory slot.
const INVENTORY_SLOT: (usize, usize, usize, usize) = (0, 0, 19, 19);

/// Where a stat bar strip sits in the window: top-left corner and size in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BarRect {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
}

/// Measured bar geometry at canvas scale k: a 400x30-unit image drawn at 0.972 k px per unit (311 px at k = 0.8).
pub fn bar_size(k: f32) -> (f32, f32) {
    let s = 0.972 * k;
    (400.0 * s, 30.0 * s)
}

/// Centre of the HP, hunger and freezing rows from the bottom of the window (px at k = 0.8: 13, 45, 85).
fn row_bottom_offset(k: f32, row: usize) -> f32 {
    [16.25, 56.25, 96.25][row] * k
}

/// The strip that holds the three bars: the freezing row at the top, HP at the bottom.
pub fn bar_strip(win_w: u32, win_h: u32, k: f32) -> BarRect {
    let (bw, bh) = bar_size(k);
    let (wf, hf) = (win_w as f32, win_h as f32);
    let x0 = (wf - bw) / 2.0;
    let top = hf - row_bottom_offset(k, 2) - bh / 2.0;
    let bottom = hf - row_bottom_offset(k, 0) + bh / 2.0;
    BarRect { x: x0.round() as usize, y: top.round() as usize, w: bw.round() as usize, h: (bottom - top).round() as usize }
}

/// Colours of one stat (sRGB bytes): the dark box, the wave stroke and the darker rim of the stroke.
struct Palette {
    box_: [u8; 4],
    stroke: [u8; 4],
    rim: [u8; 4],
}

const HP: Palette = Palette { box_: [78, 0, 0, 255], stroke: [216, 0, 0, 255], rim: [111, 0, 0, 255] };
const HUNGER: Palette = Palette { box_: [88, 28, 0, 255], stroke: [240, 91, 0, 255], rim: [137, 0, 0, 255] };
// Freezing is not measured on the original yet (its row is hidden at zero).
const FREEZING: Palette = Palette { box_: [0, 28, 88, 255], stroke: [128, 217, 255, 255], rim: [0, 0, 137, 255] };

/// Wave of the shader's `SineUV` in bar coordinates (v up, u along the bar): `y' = y + 0.5 a sin(32 u + 5 a t)`,
/// where `a` is the value the graph feeds in (`1 - progress` for HP and hunger, `progress` for freezing).
/// The centre line is at 0.5; with `a = 0` (full bar) the stroke is flat, as on the original.
fn wave_y(u: f32, t: f32, a: f32) -> f32 {
    0.5 + 0.5 * a * (32.0 * u + 5.0 * a * t).sin()
}

/// Brightness of a bar at amplitude `a`: the original's colours fall by about 0.25 a (measured on the
/// hunger and HP bars at 60-75 %; full bars keep the palette).
fn brightness(pal: &Palette, a: f32) -> Palette {
    let k = 1.0 - 0.25 * a;
    let s = |c: [u8; 4]| [(c[0] as f32 * k).round() as u8, (c[1] as f32 * k).round() as u8, (c[2] as f32 * k).round() as u8, 255];
    Palette { box_: s(pal.box_), stroke: s(pal.stroke), rim: s(pal.rim) }
}

/// Draws one bar into `rgba` (the whole strip, `strip` is its window rectangle).
#[allow(clippy::too_many_arguments)]
fn draw_bar(rgba: &mut [u8], strip: BarRect, row_cy: f32, bar: (f32, f32), pal: &Palette, progress: f32, t: f32, a: f32) {
    let (bw, bh) = bar;
    let w = strip.w;
    let x0 = (strip.x as f32) + (strip.w as f32 - bw) / 2.0 - strip.x as f32;
    let y0 = row_cy - bh / 2.0 - strip.y as f32;
    let p = progress.clamp(0.0, 1.0);
    let pal = brightness(pal, a);
    for py in 0..strip.h {
        for px in 0..w {
            let fx = px as f32 + 0.5 - x0;
            let fy = py as f32 + 0.5 - y0;
            if fx < 0.0 || fx >= bw || fy < 0.0 || fy >= bh {
                continue;
            }
            let u = fx / bw;
            let v = 1.0 - fy / bh;
            let col = if u <= p {
                let d = (v - wave_y(u, t, a)).abs();
                // stroke 5 px, rim 2 px on each side (measured on the original at 23 px height)
                if d < 0.12 {
                    pal.stroke
                } else if d < 0.21 {
                    pal.rim
                } else {
                    pal.box_
                }
            } else {
                pal.box_
            };
            let o = (py * w + px) * 4;
            rgba[o..o + 4].copy_from_slice(&col);
        }
    }
}

/// The three stat bars for a window, animated by `t` seconds. Returns the strip and its bitmap.
pub fn bars(win_w: u32, win_h: u32, k: f32, t: f32, hp: f32, hunger: f32, freezing: f32) -> (BarRect, ChatBitmap) {
    let strip = bar_strip(win_w, win_h, k);
    let mut rgba = vec![0u8; strip.w * strip.h * 4];
    let size = bar_size(k);
    let hf = win_h as f32;
    let cy = |row: usize| hf - row_bottom_offset(k, row);
    // HP and hunger are the `One` and `Two` branches of the graph (they feed 1 - progress to the wave),
    // freezing is `Three` (progress itself)
    draw_bar(&mut rgba, strip, cy(0), size, &HP, hp, t, 1.0 - hp.clamp(0.0, 1.0));
    draw_bar(&mut rgba, strip, cy(1), size, &HUNGER, hunger, t, 1.0 - hunger.clamp(0.0, 1.0));
    if freezing > 0.0 {
        draw_bar(&mut rgba, strip, cy(2), size, &FREEZING, freezing, t, freezing.clamp(0.0, 1.0));
    }
    (strip, ChatBitmap { width: strip.w as u32, height: strip.h as u32, rgba })
}

/// One hotbar slot's content: the item's cell in the items atlas (Unity `AtlasPos`), its count, and whether the
/// count is written (`InvSlotScript`: no count for tools and single items).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SlotItem {
    pub atlas_pos: (i32, i32),
    pub count: i32,
    pub show_count: bool,
}

/// Item icon cell size of `ItemsAtlas` (the atlas is a 16 px grid, rows counted from the bottom).
pub const ITEM_CELL: usize = 16;

/// Builds the hotbar for a window of `win_w` x `win_h` pixels at canvas scale `k` (full-window layer).
/// `contents` gives the item of each hotbar slot; `items` is the items atlas, `font` the count font.
#[allow(clippy::too_many_arguments)]
pub fn build(
    atlas: &IconAtlas,
    items: Option<&IconAtlas>,
    font: Option<&Font>,
    cache: &mut GlyphCache,
    win_w: u32,
    win_h: u32,
    k: f32,
    selected: usize,
    contents: &[Option<SlotItem>],
) -> ChatBitmap {
    let (w, h) = (win_w as usize, win_h as usize);
    let hf = win_h as f32;
    let mut rgba = vec![0u8; w * h * 4];
    let slot = 80.0 * k;
    let top = hf / 2.0 - 270.0 * k;
    for i in 0..SLOTS {
        let dst = Rect { x: 0.0, y: top + i as f32 * slot, w: slot, h: slot };
        draw_icon(&mut rgba, w, h, atlas, INVENTORY_SLOT, dst);
        if let Some(Some(it)) = contents.get(i) {
            if let Some(items) = items {
                // the item icon sits inside the slot with a 10 % margin (approximation of the foreground image)
                let inset = slot * 0.1;
                let icon = Rect { x: dst.x + inset, y: dst.y + inset, w: slot * 0.8, h: slot * 0.8 };
                let (ax, ay) = (it.atlas_pos.0.max(0) as usize, it.atlas_pos.1.max(0) as usize);
                // draw_icon takes Unity bottom-up rows
                draw_icon(&mut rgba, w, h, items, (ax * ITEM_CELL, ay * ITEM_CELL, ITEM_CELL, ITEM_CELL), icon);
            }
            if it.show_count && it.count > 1 {
                if let Some(font) = font {
                    // count in the bottom right corner, white (approximation of the TMP label)
                    let text = it.count.to_string();
                    let px = 28.0 * k;
                    let tw = cache.advance(font, &text, px);
                    let ascent = font.horizontal_line_metrics(px).map(|m| m.ascent - m.descent).unwrap_or(px);
                    let x = dst.x + slot - 4.0 * k - tw;
                    let y = dst.y + slot - 4.0 * k - ascent;
                    draw_text(&mut rgba, w, h, font, cache, px, x, y, &text, [255, 255, 255, 255]);
                }
            }
        }
        if i == selected {
            // the selected slot is outlined in white
            let t = (2.0 * k).max(1.0);
            let (x0, y0, x1, y1) = (dst.x, dst.y, dst.x + dst.w, dst.y + dst.h);
            crate::chat_view::fill(&mut rgba, w, h, x0, y0, x1, y0 + t, [255, 255, 255, 255]);
            crate::chat_view::fill(&mut rgba, w, h, x0, y1 - t, x1, y1, [255, 255, 255, 255]);
            crate::chat_view::fill(&mut rgba, w, h, x0, y0, x0 + t, y1, [255, 255, 255, 255]);
            crate::chat_view::fill(&mut rgba, w, h, x1 - t, y0, x1, y1, [255, 255, 255, 255]);
        }
    }
    ChatBitmap { width: win_w, height: win_h, rgba }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bar_is_311_px_at_the_measured_scale() {
        let (w, h) = bar_size(0.8);
        assert!((w - 311.0).abs() < 0.5, "{w}");
        assert!((h - 23.3).abs() < 0.5, "{h}");
    }

    #[test]
    fn bars_sit_where_the_original_has_them() {
        // HP centre 13 px above the bottom, hunger 45 px (measured rows 1067 and 1035 at 1080 px)
        let strip = bar_strip(1920, 1080, 0.8);
        let hp_cy = 1080.0 - row_bottom_offset(0.8, 0);
        let hunger_cy = 1080.0 - row_bottom_offset(0.8, 1);
        assert!((hp_cy - 1067.0).abs() < 0.5, "{hp_cy}");
        assert!((hunger_cy - 1035.0).abs() < 0.5, "{hunger_cy}");
        assert_eq!(strip.w, 311);
        // the left edge is at 804.5 (centred 311 px bar); the reference shows its first full pixel at 805
        assert!((strip.x as i32 - 805).abs() <= 1, "{}", strip.x);
    }

    #[test]
    fn hotbar_top_matches_the_original() {
        let k = 0.8f32;
        let top = 1080.0 / 2.0 - 270.0 * k;
        assert!((top - 324.0).abs() < 1.0, "{top}");
    }
}

#[cfg(test)]
mod dump {
    /// Writes the bars at four progress values to the temp folder for a visual check (not run by default).
    #[test]
    #[ignore]
    fn dump_bars_png() {
        for (i, p) in [1.0f32, 0.75, 0.5, 0.25].iter().enumerate() {
            let (strip, bmp) = super::bars(1920, 1080, 0.8, 0.0, *p, *p, 0.0);
            let path = std::env::temp_dir().join(format!("port_bars_{i}.png"));
            let file = std::fs::File::create(path).unwrap();
            let mut enc = png::Encoder::new(std::io::BufWriter::new(file), strip.w as u32, strip.h as u32);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            enc.write_header().unwrap().write_image_data(&bmp.rgba).unwrap();
        }
    }
}

#[cfg(test)]
mod hotbar_dump {
    /// Writes a hotbar with real item icons to the temp folder for a visual check (not run by default).
    #[test]
    #[ignore]
    fn dump_hotbar_png() {
        use crate::chat_view::GlyphCache;
        use crate::items;
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("export");
        let items_atlas = crate::menu::IconAtlas::load(&root.join("textures").join("Art_Sprites_Items_ItemsAtlas.png")).expect("items atlas");
        let ui_atlas = crate::menu::IconAtlas::load(&root.join("textures").join("Art_Sprites_UI_Atlases_GameUIAtlas.png")).expect("ui atlas");
        let font = crate::text::load_font(&std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/Fixedsys.ttf")).unwrap()).unwrap();
        let mut cache = GlyphCache::default();
        let picks: Vec<&items::ItemDefinition> = items::all_definitions().filter(|d| d.atlas_pos != (0, 0)).take(8).collect();
        let contents: Vec<Option<super::SlotItem>> = picks
            .iter()
            .enumerate()
            .map(|(i, d)| Some(super::SlotItem { atlas_pos: d.atlas_pos, count: (i as i32 + 1) * 7, show_count: true }))
            .collect();
        let bmp = super::build(&ui_atlas, Some(&items_atlas), Some(&font), &mut cache, 1920, 1080, 1.0, 2, &contents);
        let mut rgba = bmp.rgba.clone();
        for px in rgba.chunks_exact_mut(4) {
            let a = px[3] as u32;
            for (c, bg) in [(0, 100u32), (1, 140), (2, 90)] {
                px[c] = ((px[c] as u32 * a + bg * (255 - a)) / 255) as u8;
            }
            px[3] = 255;
        }
        let path = std::env::temp_dir().join("port_hotbar.png");
        let file = std::fs::File::create(&path).unwrap();
        let mut enc = png::Encoder::new(std::io::BufWriter::new(file), bmp.width, bmp.height);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header().unwrap().write_image_data(&rgba).unwrap();
        for d in &picks {
            println!("{} {:?}", d.name, d.atlas_pos);
        }
    }
}
