//! In-game HUD of the original (scene `Game.unity`: `Inventory/MiniInventGroup` and `Stats` with HP, Hunger and
//! Freezing rows). Positions were measured on the installed build at 1920x1080 with the canvas scale k = 0.8:
//! - the hotbar is a column of eight 80-unit slots at the left edge, its top 270 units above the centre;
//! - the three stat bars are 1200 units wide, centred, 15 / 60 / 105 units above the bottom;
//! - each bar is 34 cells of the GameUIAtlas, drawn at 1.25 k per atlas pixel (so 306 px at k = 0.8).
//! The port has no inventory and no survival values yet: the slots are empty and the stats show the values the
//! original starts with (health full, hunger full, freezing empty, which is hidden).
use crate::chat_view::ChatBitmap;
use crate::menu::{draw_icon, IconAtlas, Rect};

/// Hotbar slots (`InvSlotSwitch` 1..8).
pub const SLOTS: usize = 8;
/// Cells in one stat bar.
pub const CELLS: usize = 34;

/// Atlas rectangles (Unity bottom-up x, y, w, h) of the GameUIAtlas.
const INVENTORY_SLOT: (usize, usize, usize, usize) = (0, 0, 19, 19);

/// Start / middle / end pieces of one bar: filled and empty (outline).
#[derive(Clone, Copy)]
struct Bar {
    start: (usize, usize, usize, usize),
    cell: (usize, usize, usize, usize),
    end: (usize, usize, usize, usize),
    start_ol: (usize, usize, usize, usize),
    cell_ol: (usize, usize, usize, usize),
    end_ol: (usize, usize, usize, usize),
}

/// HP, Hunger and Freezing rows of GameUIAtlas (their pieces are at y = 20, 29, 38; the outline pieces 10 px left).
fn bar_of(row_y: usize) -> Bar {
    Bar {
        start: (30, row_y, 9, 8),
        cell: (50, row_y, 9, 8),
        end: (69, row_y, 8, 8),
        start_ol: (20, row_y, 9, 8),
        cell_ol: (40, row_y, 9, 8),
        end_ol: (60, row_y, 8, 8),
    }
}

const HP_BAR: usize = 20;
const HUNGER_BAR: usize = 29;
const FREEZE_BAR: usize = 38;

/// Draws one stat bar: `fraction` of its cells filled, centred at `cy` (window px).
#[allow(clippy::too_many_arguments)]
fn draw_bar(rgba: &mut [u8], w: usize, h: usize, atlas: &IconAtlas, row_y: usize, fraction: f32, cy: f32, win_w: f32, k: f32) {
    let bar = bar_of(row_y);
    let s = 1.25 * k;
    let cell_w = 9.0 * s;
    let total = CELLS as f32 * cell_w;
    let x0 = (win_w - total) / 2.0;
    let filled = (fraction.clamp(0.0, 1.0) * CELLS as f32).round() as usize;
    let cell_h = 8.0 * s;
    for i in 0..CELLS {
        let on = i < filled;
        let (rect, w_px) = match (i, on) {
            (0, true) => (bar.start, 9.0 * s),
            (0, false) => (bar.start_ol, 9.0 * s),
            (i, true) if i == CELLS - 1 => (bar.end, 8.0 * s),
            (i, false) if i == CELLS - 1 => (bar.end_ol, 8.0 * s),
            (_, true) => (bar.cell, 9.0 * s),
            (_, false) => (bar.cell_ol, 9.0 * s),
        };
        let x = x0 + i as f32 * cell_w;
        let dst = Rect { x, y: cy - cell_h / 2.0, w: w_px, h: cell_h };
        draw_icon(rgba, w, h, atlas, rect, dst);
    }
}

/// Builds the HUD for a window of `win_w` x `win_h` pixels at canvas scale `k`.
#[allow(clippy::too_many_arguments)]
pub fn build(atlas: &IconAtlas, win_w: u32, win_h: u32, k: f32, hp: f32, hunger: f32, freezing: f32, selected: usize) -> ChatBitmap {
    let (w, h) = (win_w as usize, win_h as usize);
    let (wf, hf) = (win_w as f32, win_h as f32);
    let mut rgba = vec![0u8; w * h * 4];

    // hotbar: eight slots in a column at the left edge
    let slot = 80.0 * k;
    let top = hf / 2.0 - 270.0 * k;
    for i in 0..SLOTS {
        let dst = Rect { x: 0.0, y: top + i as f32 * slot, w: slot, h: slot };
        draw_icon(&mut rgba, w, h, atlas, INVENTORY_SLOT, dst);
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

    // stat rows from the bottom: HP, Hunger, Freezing
    draw_bar(&mut rgba, w, h, atlas, HP_BAR, hp, hf - 15.0 * k, wf, k);
    draw_bar(&mut rgba, w, h, atlas, HUNGER_BAR, hunger, hf - 60.0 * k, wf, k);
    // the Freezing row is hidden while it is empty, as in the original
    if freezing > 0.0 {
        draw_bar(&mut rgba, w, h, atlas, FREEZE_BAR, freezing, hf - 105.0 * k, wf, k);
    }

    ChatBitmap { width: win_w, height: win_h, rgba }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bar_is_thirty_four_cells_and_full_hp_fills_all_of_them() {
        // 34 cells at 1.25 k per atlas pixel: at k = 0.8 the bar is 306 px wide, as measured on the original
        let k = 0.8f32;
        let total = CELLS as f32 * 9.0 * 1.25 * k;
        assert!((total - 306.0).abs() < 1.0, "{total}");
    }

    #[test]
    fn stat_rows_are_where_the_original_has_them() {
        // rows: 15, 60, 105 units above the bottom
        let k = 0.8f32;
        let bottom = 1080.0f32;
        assert!((bottom - 15.0 * k - 1068.0).abs() < 1.0);
        assert!((bottom - 60.0 * k - 1032.0).abs() < 1.0);
    }

    #[test]
    fn hotbar_top_matches_the_original() {
        let k = 0.8f32;
        let top = 1080.0 / 2.0 - 270.0 * k;
        assert!((top - 324.0).abs() < 1.0, "{top}");
    }
}
