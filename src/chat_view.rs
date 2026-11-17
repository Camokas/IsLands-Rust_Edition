//! Chat drawing in the layout of the original (Unity `Chat` prefab, `Message.prefab`).
//!
//! Sizes are the Unity values at the reference resolution 1920x1080 (`CanvasScaler`, match width),
//! so everything scales with the window width `k = win_w / 1920`:
//! - log (chat open): a black panel 501 x 491, black at 25 % opacity, at the top centre of the screen;
//!   the input field on top (46 px high) with the placeholder "Enter message or command";
//!   below it the messages: white, 20 px, left aligned, word wrapped at the panel width;
//! - hint (under the input, while typing a command): black at 25 %, 24 px text, one suggestion per line;
//! - feed (chat closed): the same messages at the top centre, no background, 30 s each.
//! Pure CPU logic: the bitmap is uploaded and drawn as one overlay quad by the renderer.
use crate::chat::Chat;
use fontdue::Font;
use std::collections::HashMap;

/// Unity reference width of the canvas.
pub const REF_WIDTH: f32 = 1920.0;
/// Panel width (`Panel` RectTransform, 501.32).
const PANEL_W: f32 = 501.32;
/// Panel height with the input field (`Panel` of the open chat, 490.78).
const PANEL_LOG_H: f32 = 490.78;
/// Input field height (45.76).
const INPUT_H: f32 = 45.76;
/// Feed height when the chat is closed (`MinimizedChat/Panel`, 152.33).
const FEED_H: f32 = 152.33;
/// Message text size (`Message.prefab`, 20).
const MSG_PX: f32 = 20.0;
/// Typed text size (input field text, auto sized; 24 at the reference size).
const INPUT_PX: f32 = 24.0;
/// Placeholder size (`Placeholder`, 14).
const PLACEHOLDER_PX: f32 = 14.0;
/// Hint text size (`Hint/Text`, 24).
const HINT_PX: f32 = 24.0;
/// Horizontal inner padding of the messages and the input text, at the reference size.
const PAD_X: f32 = 8.0;
/// Placeholder text (`Placeholder/m_text`).
pub const PLACEHOLDER: &str = "Enter message or command";

/// A rendered chat area: RGBA8 with straight alpha, and its top-left corner in window pixels.
pub struct ChatBitmap {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Glyph coverage cache: fontdue rasterises each (char, size) once.
#[derive(Default)]
pub struct GlyphCache {
    glyphs: HashMap<(char, u32), (fontdue::Metrics, Vec<u8>)>,
}

impl GlyphCache {
    fn get(&mut self, font: &Font, c: char, px: f32) -> &(fontdue::Metrics, Vec<u8>) {
        self.glyphs.entry((c, (px * 100.0) as u32)).or_insert_with(|| font.rasterize(c, px))
    }

    pub fn advance(&mut self, font: &Font, text: &str, px: f32) -> f32 {
        text.chars().map(|c| self.get(font, c, px).0.advance_width).sum()
    }
}

/// Greedy word wrap of `text` into lines no wider than `max_w` (a word longer than the line is split).
pub fn wrap(text: &str, max_w: f32, width_of: &mut dyn FnMut(&str) -> f32) -> Vec<String> {
    let mut lines = Vec::new();
    let mut cur = String::new();
    for word in text.split(' ') {
        let candidate = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
        if width_of(&candidate) <= max_w || cur.is_empty() {
            cur = candidate;
            // a single word wider than the line is cut by characters
            while width_of(&cur) > max_w && cur.chars().count() > 1 {
                let mut cut = cur.chars().count() - 1;
                while cut > 1 && width_of(&cur.chars().take(cut).collect::<String>()) > max_w {
                    cut -= 1;
                }
                let head: String = cur.chars().take(cut).collect();
                lines.push(head);
                cur = cur.chars().skip(cut).collect();
            }
        } else {
            lines.push(std::mem::take(&mut cur));
            cur = word.to_string();
        }
    }
    if !cur.is_empty() || lines.is_empty() {
        lines.push(cur);
    }
    lines
}

/// Source-over blend of straight-alpha colour `src` onto the RGBA pixel at `i`.
fn over(dst: &mut [u8], i: usize, src: [u8; 4]) {
    let sa = src[3] as f32 / 255.0;
    if sa <= 0.0 {
        return;
    }
    let da = dst[i + 3] as f32 / 255.0;
    let oa = sa + da * (1.0 - sa);
    if oa <= 0.0 {
        return;
    }
    for c in 0..3 {
        let s = src[c] as f32 / 255.0;
        let d = dst[i + c] as f32 / 255.0;
        let o = (s * sa + d * da * (1.0 - sa)) / oa;
        dst[i + c] = (o * 255.0).round().clamp(0.0, 255.0) as u8;
    }
    dst[i + 3] = (oa * 255.0).round().clamp(0.0, 255.0) as u8;
}

pub fn fill(dst: &mut [u8], bw: usize, bh: usize, x0: f32, y0: f32, x1: f32, y1: f32, color: [u8; 4]) {
    let (x0, y0) = (x0.max(0.0) as usize, y0.max(0.0) as usize);
    let (x1, y1) = ((x1.ceil() as usize).min(bw), (y1.ceil() as usize).min(bh));
    for y in y0..y1 {
        for x in x0..x1 {
            over(dst, (y * bw + x) * 4, color);
        }
    }
}

/// Draws `text` with its top-left at (x, top) in bitmap pixels; returns nothing (clipped to the bitmap).
#[allow(clippy::too_many_arguments)]
pub fn draw_text(
    dst: &mut [u8],
    bw: usize,
    bh: usize,
    font: &Font,
    cache: &mut GlyphCache,
    px: f32,
    x: f32,
    top: f32,
    text: &str,
    color: [u8; 4],
) {
    let ascent = font.horizontal_line_metrics(px).map(|m| m.ascent).unwrap_or(px * 0.8);
    let baseline = top + ascent;
    let mut pen = x;
    for c in text.chars() {
        let (m, cov) = cache.get(font, c, px).clone();
        let gx = pen + m.xmin as f32;
        let gy = baseline - (m.height as f32 + m.ymin as f32);
        for row in 0..m.height {
            for col in 0..m.width {
                let a = cov[row * m.width + col];
                if a == 0 {
                    continue;
                }
                let (x, y) = (gx as i32 + col as i32, gy as i32 + row as i32);
                if x < 0 || y < 0 || x as usize >= bw || y as usize >= bh {
                    continue;
                }
                let alpha = (a as u32 * color[3] as u32 / 255) as u8;
                over(dst, (y as usize * bw + x as usize) * 4, [color[0], color[1], color[2], alpha]);
            }
        }
        pen += m.advance_width;
    }
}

/// Builds the chat area for the current state; `None` when there is nothing to show.
pub fn build(chat: &Chat, font: &Font, cache: &mut GlyphCache, win_w: u32) -> Option<ChatBitmap> {
    let k = win_w as f32 / REF_WIDTH;
    let panel_w = (PANEL_W * k).round();
    let msg_px = MSG_PX * k;
    let text_w = panel_w - 2.0 * PAD_X * k;
    let line_h = (msg_px * 1.2).ceil();
    let white = [255, 255, 255, 255];

    if chat.open {
        let (bw, bh) = (panel_w as usize, (PANEL_LOG_H * k).round() as usize);
        let mut rgba = vec![0u8; bw * bh * 4];
        // panel background: black, 25 %
        fill(&mut rgba, bw, bh, 0.0, 0.0, bw as f32, bh as f32, [0, 0, 0, 64]);
        // input field: a lighter strip on top
        let input_h = INPUT_H * k;
        fill(&mut rgba, bw, bh, 0.0, 0.0, bw as f32, input_h, [255, 255, 255, 26]);
        let input_px = INPUT_PX * k;
        let input_top = (input_h - input_px * 1.2) / 2.0;
        if chat.input.is_empty() {
            let ph_px = PLACEHOLDER_PX * k;
            let top = (input_h - ph_px * 1.2) / 2.0;
            draw_text(&mut rgba, bw, bh, font, cache, ph_px, PAD_X * k, top, PLACEHOLDER, [255, 255, 255, 128]);
        } else {
            draw_text(&mut rgba, bw, bh, font, cache, input_px, PAD_X * k, input_top, &format!("{}_", chat.input), white);
        }
        // messages: stacked from the top of the scroll area; the newest lines stay visible
        let mut lines: Vec<String> = Vec::new();
        for text in chat.visible_texts() {
            lines.extend(wrap(&text, text_w, &mut |s| cache.advance(font, s, msg_px)));
        }
        let area_top = input_h + MSG_PAD * k;
        let area_h = bh as f32 - area_top;
        let fit = ((area_h / line_h).floor() as usize).max(0);
        let skip = lines.len().saturating_sub(fit);
        for (i, line) in lines.iter().skip(skip).enumerate() {
            let top = area_top + i as f32 * line_h;
            draw_text(&mut rgba, bw, bh, font, cache, msg_px, PAD_X * k, top, line, white);
        }
        // hint under the input while typing a command
        let hints = chat.suggestions();
        if !hints.is_empty() {
            let hint_px = HINT_PX * k;
            let hint_lh = (hint_px * 1.2).ceil();
            let w = hints.iter().map(|h| cache.advance(font, h, hint_px)).fold(0.0f32, f32::max) + 2.0 * PAD_X * k;
            let h = hints.len() as f32 * hint_lh + 2.0 * PAD_X * k * 0.5;
            fill(&mut rgba, bw, bh, PAD_X * k * 0.5, input_h, PAD_X * k * 0.5 + w, input_h + h, [0, 0, 0, 64]);
            for (i, hint) in hints.iter().enumerate() {
                let top = input_h + PAD_X * k * 0.25 + i as f32 * hint_lh;
                let color = if Some(i) == chat.tab_index() { white } else { [255, 255, 255, 170] };
                draw_text(&mut rgba, bw, bh, font, cache, hint_px, PAD_X * k * 0.5 + PAD_X * k * 0.5, top, hint, color);
            }
        }
        Some(ChatBitmap { width: bw as u32, height: bh as u32, rgba })
    } else {
        // feed: no background, the newest lines at the bottom of the area
        let bh = (FEED_H * k).round() as usize;
        let bw = panel_w as usize;
        let mut lines: Vec<String> = Vec::new();
        for text in chat.visible_texts() {
            lines.extend(wrap(&text, text_w, &mut |s| cache.advance(font, s, msg_px)));
        }
        if lines.is_empty() {
            return None;
        }
        let mut rgba = vec![0u8; bw * bh * 4];
        let fit = (bh as f32 / line_h).floor() as usize;
        let skip = lines.len().saturating_sub(fit);
        let shown = &lines[skip..];
        let top0 = bh as f32 - shown.len() as f32 * line_h;
        for (i, line) in shown.iter().enumerate() {
            draw_text(&mut rgba, bw, bh, font, cache, msg_px, PAD_X * k, top0 + i as f32 * line_h, line, white);
        }
        Some(ChatBitmap { width: bw as u32, height: bh as u32, rgba })
    }
}

/// Space between the input field and the messages (`Scroll View` offset, at the reference size).
const MSG_PAD: f32 = 4.0;

/// Top-left corner of the chat bitmap in window pixels: top centre of the screen.
pub fn origin(win_w: u32, bitmap_w: u32) -> (f32, f32) {
    (((win_w.saturating_sub(bitmap_w)) as f32 / 2.0).round(), 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrap_breaks_at_words_and_keeps_short_text() {
        let mut w = |s: &str| s.chars().count() as f32;
        assert_eq!(wrap("short", 20.0, &mut w), vec!["short".to_string()]);
        assert_eq!(wrap("one two three", 8.0, &mut w), vec!["one two".to_string(), "three".to_string()]);
    }

    #[test]
    fn wrap_cuts_a_long_word() {
        let mut w = |s: &str| s.chars().count() as f32;
        let lines = wrap("abcdefghij", 4.0, &mut w);
        assert!(lines.iter().all(|l| l.chars().count() <= 4), "{lines:?}");
        assert_eq!(lines.concat(), "abcdefghij");
    }

    #[test]
    fn over_blends_alpha() {
        let mut px = [0u8, 0, 0, 0];
        over(&mut px, 0, [255, 255, 255, 128]);
        assert_eq!(px[3], 128);
        assert!(px[0] >= 254);
    }

    #[test]
    fn origin_is_top_centre() {
        assert_eq!(origin(1280, 400), (440.0, 0.0));
    }
}
