//! Pause menu and settings, laid out as in the original (`PauseScript`, `SettingsScreenManager`,
//! scenes `Game.unity` and `SettingsScreen.prefab`). Positions come from the Unity anchors at the
//! 1920x1080 reference; `k` is the canvas scale (`win_w * UIScale / 1920`, match-width CanvasScaler).
//!
//! Every control of the original is drawn. The port acts on the ones it has systems for (see the
//! menu handlers in `bin/islands.rs`); the others store their value in `GameSettings` until their systems exist.
use crate::chat_view::{draw_text, fill, ChatBitmap, GlyphCache, REF_WIDTH};
use crate::settings::{normalize_ui_scale, GameSettings};
use fontdue::Font;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Pause,
    Settings,
}

/// Tabs of the settings screen (`Categories`: Game, Sound, Controls).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Game,
    Sound,
    Controls,
    /// Options only the Rust edition has
    Rust,
}

/// The tabs in the order they are listed.
pub const CATEGORIES: [Category; 4] = [Category::Game, Category::Sound, Category::Controls, Category::Rust];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    Resume,
    OpenSettings,
    Guide,
    Exit,
    Reset,
    Tab(Category),
    Fullscreen,
    VSync,
    Fps,
    Draw,
    Pregen,
    WaitAll,
    Grass,
    Structures,
    Npc,
    Fog,
    UiScale,
    MusicPanel,
    Language,
    /// Rust tab: draw distance typed as any number
    DrawExt,
    /// Rust tab: far plane of the camera in blocks
    FarPlane,
    /// Rust tab: chunks fade in out of the mist
    ChunkFade,
    TotalVol,
    UiVol,
    GameVol,
    MusicVol,
    Binding(usize),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px < self.x + self.w && py >= self.y && py < self.y + self.h
    }
}

/// Open menu: the screen, the category tab, the slider being dragged, and the UI scale text while edited.
#[derive(Debug)]
pub struct Menu {
    pub screen: Option<Screen>,
    pub category: Category,
    pub drag: Option<Item>,
    pub editing: Option<String>,
    /// which input field the text belongs to (UI scale or the Rust draw distance)
    pub editing_item: Option<Item>,
}

impl Default for Menu {
    fn default() -> Self {
        Menu { screen: None, category: Category::Game, drag: None, editing: None, editing_item: None }
    }
}

impl Menu {
    pub fn is_open(&self) -> bool {
        self.screen.is_some()
    }

    /// Esc with the game running: the pause menu opens.
    pub fn open(&mut self) {
        self.screen = Some(Screen::Pause);
        self.drag = None;
        self.editing = None;
        self.editing_item = None;
    }
}

/// Reference-to-window scale of the canvas.
pub fn canvas_k(win_w: f32, ui_scale: f32) -> f32 {
    win_w * ui_scale / REF_WIDTH
}

#[derive(Clone, Copy, Debug)]
enum Kind {
    Toggle,
    Slider { min: f32, max: f32, step: f32 },
    Input,
    Dropdown,
}

/// One setting row: label, vertical centre (window px), label size, control, value box and click area.
#[derive(Clone, Debug)]
struct Row {
    item: Item,
    label: &'static str,
    cy: f32,
    font: f32,
    label_w: f32,
    kind: Kind,
    control: Rect,
    /// value box (Count) and whether its text is right aligned
    count: Option<(Rect, bool)>,
    hit: Rect,
}

/// Button rectangles of the pause menu: centre column, 268 x 78 at the reference, centres at -132, -44, +44, +132.
fn pause_buttons(win_w: f32, win_h: f32, k: f32) -> Vec<(Item, &'static str, Rect)> {
    let (cx, cy) = (win_w / 2.0, win_h / 2.0);
    let (w, h) = (268.0 * k, 78.0 * k);
    let at = |dy: f32| Rect { x: cx - w / 2.0, y: cy + dy * k - h / 2.0, w, h };
    vec![
        (Item::Resume, "Resume", at(-132.0)),
        (Item::OpenSettings, "Settings", at(-44.0)),
        (Item::Guide, "Guide", at(44.0)),
        (Item::Exit, "Save & Exit", at(132.0)),
    ]
}

/// Reset button of the Controls tab: bottom right corner, 305 x 82 at the reference, 10 px from the edges.
fn reset_button(win_w: f32, win_h: f32, k: f32) -> Rect {
    let (w, h) = (305.2633 * k, 82.17432 * k);
    Rect { x: win_w - 10.0 * k - w, y: win_h - 10.0 * k - h, w, h }
}

/// Category tab: a 90 x 90 square left of the panel, centres at 477.5 / 587.5 / 697.5 from the top.
fn tab_rect(cat: Category, win_w: f32, k: f32) -> Rect {
    let left = win_w / 2.0 - 460.0 * k;
    let y = match cat {
        Category::Game => 477.5,
        Category::Sound => 587.5,
        Category::Controls => 697.5,
        Category::Rust => 807.5,
    };
    Rect { x: left - 110.0 * k, y: y * k - 45.0 * k, w: 90.0 * k, h: 90.0 * k }
}

/// Rows of the Game and Sound tabs, with their centres and controls from the prefab.
fn rows(cat: Category, win_w: f32, k: f32) -> Vec<Row> {
    let top = 95.7 * k;
    let left = win_w / 2.0 - 460.0 * k;
    let right = left + 920.0 * k;
    let hit = |off: f32| Rect { x: left, y: top + off * k - 35.0 * k, w: right - left, h: 70.0 * k };
    let toggle = |off: f32| Rect { x: left + 420.0 * k, y: top + off * k - 30.0 * k, w: 60.0 * k, h: 60.0 * k };
    let input = |off: f32| Rect { x: left + 420.0 * k, y: top + off * k - 35.0 * k, w: 136.0 * k, h: 70.0 * k };
    let dropdown = |off: f32| Rect { x: left + 420.0 * k, y: top + off * k - 30.0 * k, w: 240.0 * k, h: 60.0 * k };
    let count_box = |off: f32| Rect { x: left + 422.0 * k, y: top + off * k - 27.0 * k, w: 80.0 * k, h: 54.0 * k };
    let track = |off: f32| Rect { x: left + 522.0 * k, y: top + off * k - 6.0 * k, w: 370.0 * k, h: 12.0 * k };
    let s_count = |off: f32| Rect { x: left + 292.0 * k, y: top + off * k - 27.0 * k, w: 80.0 * k, h: 54.0 * k };
    let s_track = |off: f32| Rect { x: left + 393.0 * k, y: top + off * k - 6.0 * k, w: 370.0 * k, h: 12.0 * k };
    let sl = |min: f32, max: f32, step: f32| Kind::Slider { min, max, step };
    let mk = |item: Item, label: &'static str, off: f32, font: f32, label_w: f32, kind: Kind, control: Rect, count: Option<(Rect, bool)>| Row {
        item,
        label,
        cy: top + off * k,
        font,
        label_w,
        kind,
        control,
        count,
        hit: hit(off),
    };
    match cat {
        Category::Game => vec![
            mk(Item::Fullscreen, "Fullscreen", 105.0, 53.55, 397.0, Kind::Toggle, toggle(105.0), None),
            mk(Item::VSync, "Vertical Sync", 170.0, 53.55, 397.0, Kind::Toggle, toggle(170.0), None),
            mk(Item::Fps, "FPS Limit", 231.8, 53.55, 397.0, sl(1.0, 1000.0, 1.0), track(231.8), Some((count_box(231.8), false))),
            mk(Item::Draw, "Draw Distance", 320.4, 53.55, 397.0, sl(2.0, 64.0, 1.0), track(320.4), Some((count_box(320.4), false))),
            mk(Item::Pregen, "Pre-generated Area", 379.0, 45.25, 397.0, sl(0.0, 16.0, 1.0), track(379.0), Some((count_box(379.0), false))),
            mk(Item::WaitAll, "Wait All Chunks", 440.7, 53.55, 397.0, Kind::Toggle, toggle(440.7), None),
            mk(Item::Grass, "Grass Draw Distance", 502.5, 43.9, 397.0, sl(0.0, 1.0, 0.1), track(502.5), Some((count_box(502.5), false))),
            mk(Item::Structures, "Structures Draw Distance", 561.1, 34.4, 397.0, sl(0.0, 1.0, 0.1), track(561.1), Some((count_box(561.1), false))),
            mk(Item::Npc, "NPC Draw Distance", 619.7, 49.35, 397.0, sl(0.0, 1.0, 0.1), track(619.7), Some((count_box(619.7), false))),
            mk(Item::Fog, "Fog", 711.5, 53.55, 397.0, Kind::Toggle, toggle(711.5), None),
            mk(Item::UiScale, "UI Scale", 857.0, 53.55, 397.0, Kind::Input, input(857.0), None),
            mk(Item::MusicPanel, "Music Panel", 927.4, 53.55, 397.0, Kind::Toggle, toggle(927.4), None),
            mk(Item::Language, "Language", 989.9, 53.55, 397.0, Kind::Dropdown, dropdown(989.9), None),
        ],
        Category::Sound => vec![
            mk(Item::TotalVol, "Total volume", 101.8, 46.7, 270.0, sl(0.0, 100.0, 1.0), s_track(101.8), Some((s_count(101.8), true))),
            mk(Item::UiVol, "UI volume", 160.4, 53.55, 270.0, sl(0.0, 100.0, 1.0), s_track(160.4), Some((s_count(160.4), true))),
            mk(Item::GameVol, "Game volume", 219.0, 51.1, 270.0, sl(0.0, 100.0, 1.0), s_track(219.0), Some((s_count(219.0), true))),
            mk(Item::MusicVol, "Music volume", 277.5, 46.7, 270.0, sl(0.0, 100.0, 1.0), s_track(277.5), Some((s_count(277.5), true))),
        ],
        Category::Controls => Vec::new(),
        Category::Rust => vec![
            mk(Item::DrawExt, "Custom Draw Distance", 105.0, 53.55, 397.0, Kind::Input, input(105.0), None),
            mk(Item::FarPlane, "Camera Far Plane", 175.0, 53.55, 397.0, Kind::Input, input(175.0), None),
            mk(Item::ChunkFade, "Chunk Fade-In", 245.0, 53.55, 397.0, Kind::Toggle, toggle(245.0), None),
        ],
    }
}

/// Key bindings of the Controls tab (action name, key text). The original builds this grid at runtime from the
/// input actions (`BindingGridBuilder`); the list here is the keyboard part of the Gameplay map.
pub const BINDINGS: [(&str, &str); 12] = [
    ("Move", "W A S D"),
    ("Jump", "Space"),
    ("Sprint", "Caps Lock"),
    ("Crouch", "Shift"),
    ("Inventory", "E"),
    ("Chat", "T"),
    ("Info", "F1"),
    ("Music Panel", "F9"),
    ("Escape", "Esc"),
    ("Tab", "Tab"),
    ("Undo", "Ctrl Z"),
    ("Cam Zoom", "Mouse Wheel"),
];

/// Rectangle of binding row `i` on the Controls tab.
fn binding_row(i: usize, win_w: f32, k: f32) -> Rect {
    let top = 95.7 * k;
    let left = win_w / 2.0 - 460.0 * k;
    Rect { x: left, y: top + (105.0 + 62.0 * i as f32) * k - 28.0 * k, w: 920.0 * k, h: 56.0 * k }
}

/// Clickable items of the open screen with their rectangles (window px).
pub fn hit_items(menu: &Menu, s: &GameSettings, win_w: f32, win_h: f32) -> Vec<(Item, Rect)> {
    let k = canvas_k(win_w, s.ui_scale);
    match menu.screen {
        None => Vec::new(),
        Some(Screen::Pause) => pause_buttons(win_w, win_h, k).into_iter().map(|(i, _, r)| (i, r)).collect(),
        Some(Screen::Settings) => {
            let mut v: Vec<(Item, Rect)> = Vec::new();
            for cat in CATEGORIES {
                v.push((Item::Tab(cat), tab_rect(cat, win_w, k)));
            }
            match menu.category {
                Category::Controls => {
                    for i in 0..BINDINGS.len() {
                        v.push((Item::Binding(i), binding_row(i, win_w, k)));
                    }
                    v.push((Item::Reset, reset_button(win_w, win_h, k)));
                }
                cat => {
                    for r in rows(cat, win_w, k) {
                        v.push((r.item, r.hit));
                    }
                }
            }
            v
        }
    }
}

/// Item under the cursor, sliders and the input included.
pub fn item_at(menu: &Menu, s: &GameSettings, win_w: f32, win_h: f32, x: f32, y: f32) -> Option<Item> {
    hit_items(menu, s, win_w, win_h).into_iter().find(|(_, r)| r.contains(x, y)).map(|(i, _)| i)
}

/// Slider range (min, max, step) of an item, and its track in window px.
pub fn slider_track(item: Item, s: &GameSettings, win_w: f32, _win_h: f32) -> Option<(f32, f32, f32, Rect)> {
    let k = canvas_k(win_w, s.ui_scale);
    for cat in [Category::Game, Category::Sound] {
        for r in rows(cat, win_w, k) {
            if r.item == item {
                if let Kind::Slider { min, max, step } = r.kind {
                    return Some((min, max, step, r.control));
                }
            }
        }
    }
    None
}

/// Value of a slider for the pointer position `x` (clamped to the track), rounded to its step.
pub fn slider_value(item: Item, s: &GameSettings, win_w: f32, win_h: f32, x: f32) -> Option<f32> {
    let (min, max, step, track) = slider_track(item, s, win_w, win_h)?;
    let t = ((x - track.x) / track.w).clamp(0.0, 1.0);
    let v = min + (max - min) * t;
    Some((v / step).round() * step)
}

/// Writes a slider value into the settings (the caller applies it to the running game).
pub fn set_slider(item: Item, value: f32, s: &mut GameSettings) {
    match item {
        Item::Fps => s.fps_limit = value.round() as i32,
        Item::Draw => s.draw_distance = value.round() as i32,
        Item::Pregen => s.pregenerated_area = value.round() as i32,
        Item::Grass => s.grass_draw_dist = (value * 10.0).round() / 10.0,
        Item::Structures => s.structures_draw_dist = (value * 10.0).round() / 10.0,
        Item::Npc => s.npc_draw_distance = (value * 10.0).round() / 10.0,
        Item::TotalVol => s.total_volume = value / 100.0,
        Item::UiVol => s.ui_volume = value / 100.0,
        Item::GameVol => s.game_volume = value / 100.0,
        Item::MusicVol => s.music_volume = value / 100.0,
        _ => {}
    }
}

/// Number a slider shows and moves by, as the settings hold it.
fn slider_number(item: Item, s: &GameSettings) -> f32 {
    match item {
        Item::Fps => s.fps_limit as f32,
        Item::Draw => s.draw_distance as f32,
        Item::Pregen => s.pregenerated_area as f32,
        Item::Grass => s.grass_draw_dist,
        Item::Structures => s.structures_draw_dist,
        Item::Npc => s.npc_draw_distance,
        Item::TotalVol => s.total_volume * 100.0,
        Item::UiVol => s.ui_volume * 100.0,
        Item::GameVol => s.game_volume * 100.0,
        Item::MusicVol => s.music_volume * 100.0,
        _ => 0.0,
    }
}

/// Text shown next to a slider, like the `Count` labels of the original.
fn slider_text(item: Item, s: &GameSettings) -> String {
    match item {
        Item::Fps if s.fps_limit >= 1000 => "No limit".to_string(),
        Item::Fps | Item::Draw | Item::Pregen | Item::TotalVol | Item::UiVol | Item::GameVol | Item::MusicVol => {
            format!("{}", slider_number(item, s).round() as i64)
        }
        _ => format!("{}", slider_number(item, s)),
    }
}

/// `ToString("0.##")` for the UI scale input.
pub fn format_ui_scale(v: f32) -> String {
    let s = format!("{:.2}", normalize_ui_scale(v));
    let t = s.trim_end_matches('0').trim_end_matches('.');
    t.to_string()
}

/// Pixels of the UI atlas (`UIAtlas.psd`, exported), used for the category icons.
pub struct IconAtlas {
    pub w: usize,
    pub h: usize,
    pub rgba: Vec<u8>,
}

impl IconAtlas {
    pub fn load(path: &Path) -> Option<IconAtlas> {
        let file = std::fs::File::open(path).ok()?;
        let mut reader = png::Decoder::new(std::io::BufReader::new(file)).read_info().ok()?;
        let mut buf = vec![0u8; reader.output_buffer_size()?];
        let info = reader.next_frame(&mut buf).ok()?;
        let (w, h) = (info.width as usize, info.height as usize);
        let rgba = match info.color_type {
            png::ColorType::Rgba => buf[..w * h * 4].to_vec(),
            png::ColorType::Rgb => buf[..w * h * 3].chunks(3).flat_map(|c| [c[0], c[1], c[2], 255]).collect(),
            _ => return None,
        };
        Some(IconAtlas { w, h, rgba })
    }
}

/// Sprite rectangle of a category icon in the UI atlas (Unity bottom-up coordinates: x, y, w, h).
fn icon_of(cat: Category) -> (usize, usize, usize, usize) {
    match cat {
        Category::Game => (22, 0, 11, 11),     // Gear_Icon
        Category::Sound => (11, 0, 11, 11),    // Sound_Icon
        Category::Controls => (33, 0, 11, 11), // Gamepad_Icon
        Category::Rust => (0, 0, 11, 11),      // Console_Icon
    }
}

const BLACK: [u8; 4] = [0, 0, 0, 255];
const WHITE: [u8; 4] = [255, 255, 255, 255];
const BUTTON_TEXT: [u8; 4] = [50, 50, 50, 255];

/// Text centred in `r`. Like the original's auto-sizing TMP labels, the size drops (not below 18 * k)
/// until the text fits in 90% of the rectangle.
#[allow(clippy::too_many_arguments)]
fn text_centered(dst: &mut [u8], bw: usize, bh: usize, font: &Font, cache: &mut GlyphCache, px: f32, k: f32, r: Rect, s: &str, color: [u8; 4]) {
    let min_px = 18.0 * k;
    let mut px = px;
    while px > min_px && cache.advance(font, s, px) > r.w * 0.9 {
        px -= 1.0;
    }
    let tw = cache.advance(font, s, px);
    let ascent = font.horizontal_line_metrics(px).map(|m| m.ascent - m.descent).unwrap_or(px);
    let top = r.y + (r.h - ascent) / 2.0;
    draw_text(dst, bw, bh, font, cache, px, r.x + (r.w - tw) / 2.0, top, s, color);
}

/// Largest size up to `px` (not below 18 * k of the reference scale) at which `s` fits in `max_w`.
fn fit_px(font: &Font, cache: &mut GlyphCache, s: &str, px: f32, max_w: f32, k: f32) -> f32 {
    let mut p = px;
    while p > 18.0 * k && cache.advance(font, s, p) > max_w {
        p -= 1.0;
    }
    p
}

/// Builds the full-window overlay for the open screen; `None` when the menu is closed.
pub fn build(menu: &Menu, s: &GameSettings, font: &Font, cache: &mut GlyphCache, icons: Option<&IconAtlas>, win_w: u32, win_h: u32) -> Option<ChatBitmap> {
    let screen = menu.screen?;
    let (w, h) = (win_w as usize, win_h as usize);
    let (wf, hf) = (win_w as f32, win_h as f32);
    let k = canvas_k(wf, s.ui_scale);
    let mut rgba = vec![0u8; w * h * 4];
    match screen {
        Screen::Pause => {
            // PauseScript: BG black at alpha 0.5, buttons in the centre column
            fill(&mut rgba, w, h, 0.0, 0.0, wf, hf, [0, 0, 0, 128]);
            for (_, label, r) in pause_buttons(wf, hf, k) {
                round_rect(&mut rgba, w, h, r, 8.0 * k, WHITE);
                text_centered(&mut rgba, w, h, font, cache, 55.0 * k, k, r, label, BUTTON_TEXT);
            }
        }
        Screen::Settings => {
            // SettingsScreen: BG black at alpha 0.847
            fill(&mut rgba, w, h, 0.0, 0.0, wf, hf, [0, 0, 0, 216]);
            let left = wf / 2.0 - 460.0 * k;
            // ScrollView (white at alpha 0.196) and the Cover title bar (white at 0.784)
            let panel = Rect { x: left, y: 95.7 * k, w: 920.0 * k, h: hf - 95.7 * k };
            fill(&mut rgba, w, h, panel.x, panel.y, panel.x + panel.w, panel.y + panel.h, [255, 255, 255, 50]);
            let title = Rect { x: left, y: 0.0, w: 920.0 * k, h: 95.7 * k };
            fill(&mut rgba, w, h, title.x, title.y, title.x + title.w, title.y + title.h, [255, 255, 255, 200]);
            let title_text = match menu.category {
                Category::Game => "Game Settings",
                Category::Sound => "Sound Setttings",
                Category::Controls => "Controls Settings",
                Category::Rust => "Rust Settings",
            };
            text_centered(&mut rgba, w, h, font, cache, 85.7 * k, k, title, title_text, WHITE);

            // category tabs with their icons
            for cat in CATEGORIES {
                let t = tab_rect(cat, wf, k);
                round_rect(&mut rgba, w, h, t, 8.0 * k, [255, 255, 255, 230]);
                if let Some(icons) = icons {
                    let (ix, iy, iw, ih) = icon_of(cat);
                    let size = 60.0 * k;
                    let dst = Rect { x: t.x + (t.w - size) / 2.0, y: t.y + (t.h - size) / 2.0, w: size, h: size };
                    draw_icon(&mut rgba, w, h, icons, (ix, iy, iw, ih), dst);
                }
            }

            match menu.category {
                Category::Controls => {
                    let header = Rect { x: left, y: 95.7 * k + 35.0 * k - 35.0 * k, w: 920.0 * k, h: 70.0 * k };
                    fill(&mut rgba, w, h, header.x, header.y, header.x + header.w, header.y + header.h, [255, 255, 255, 180]);
                    text_centered(&mut rgba, w, h, font, cache, 70.0 * k, k, header, "Bindings", WHITE);
                    for (i, (action, key)) in BINDINGS.iter().enumerate() {
                        let r = binding_row(i, wf, k);
                        fill(&mut rgba, w, h, r.x, r.y, r.x + r.w, r.y + r.h, [255, 255, 255, 50]);
                        draw_text(&mut rgba, w, h, font, cache, 40.0 * k, r.x + 12.0 * k, r.y + (r.h - 40.0 * k) / 2.0, action, WHITE);
                        let kr = Rect { x: r.x + 560.0 * k, y: r.y + 6.0 * k, w: 340.0 * k, h: r.h - 12.0 * k };
                        fill(&mut rgba, w, h, kr.x, kr.y, kr.x + kr.w, kr.y + kr.h, [255, 255, 255, 60]);
                        text_centered(&mut rgba, w, h, font, cache, 40.0 * k, k, kr, key, WHITE);
                    }
                    round_rect(&mut rgba, w, h, reset_button(wf, hf, k), 8.0 * k, WHITE);
                    text_centered(&mut rgba, w, h, font, cache, 39.05 * k, k, reset_button(wf, hf, k), "Reset to default", BUTTON_TEXT);
                }
                cat => {
                    // group headers: Graphics and UI on the Game tab, Volume on the Sound tab
                    let headers: &[(f32, &str)] = match cat {
                        Category::Game => &[(35.0, "Graphics"), (781.0, "UI")],
                        Category::Rust => &[(35.0, "Rendering")],
                        _ => &[(35.0, "Volume")],
                    };
                    for (off, label) in headers {
                        let r = Rect { x: left, y: 95.7 * k + off * k - 35.0 * k, w: 920.0 * k, h: 70.0 * k };
                        fill(&mut rgba, w, h, r.x, r.y, r.x + r.w, r.y + r.h, [255, 255, 255, 180]);
                        text_centered(&mut rgba, w, h, font, cache, 65.0 * k, k, r, label, WHITE);
                    }
                    if cat == Category::Rust {
                        // the cap on generation is explained where the number is typed
                        let lines = [
                            "Draw distance: any number of chunks. Chunks past the far plane can never be",
                            "seen, so values above that cost nothing extra.",
                            "Far plane: how far the camera sees, in blocks (64 to 4096, the original is 1000).",
                            "Past about 2000 the depth buffer gets coarse and far terrain can flicker.",
                            "Chunk fade-in: new chunks fade in out of the mist instead of appearing at once.",
                        ];
                        // one size for every line: the smallest at which the longest still fits
                        let px = lines.iter().map(|l| fit_px(font, cache, l, 28.0 * k, 900.0 * k, k)).fold(f32::MAX, f32::min);
                        for (i, line) in lines.iter().enumerate() {
                            let gap = if i >= 2 { 12.0 } else { 0.0 };
                            draw_text(&mut rgba, w, h, font, cache, px, left + 10.0 * k, 95.7 * k + (320.0 + gap + 34.0 * i as f32) * k, line, WHITE);
                        }
                    }
                    for row in rows(cat, wf, k) {
                        let label_px = fit_px(font, cache, row.label, row.font * k, row.label_w * k, k);
                        draw_text(&mut rgba, w, h, font, cache, label_px, row.hit.x, row.cy - label_px / 2.0, row.label, WHITE);
                        match row.kind {
                            Kind::Toggle => {
                                let on = match row.item {
                                    Item::Fullscreen => s.fullscreen,
                                    Item::VSync => s.v_sync,
                                    Item::Fog => s.fog,
                                    Item::WaitAll => s.wait_all_chunks,
                                    Item::MusicPanel => s.music_panel,
                                    Item::ChunkFade => s.chunk_fade_in,
                                    _ => false,
                                };
                                toggle_box(&mut rgba, w, h, row.control, on, k, font, cache);
                            }
                            Kind::Input => {
                                let editing = menu.editing.is_some() && menu.editing_item == Some(row.item);
                                let text = match (&menu.editing, editing) {
                                    (Some(t), true) => t.clone(),
                                    _ if row.item == Item::DrawExt => s.draw_distance.to_string(),
                                    _ if row.item == Item::FarPlane => format!("{}", s.far_plane.round() as i32),
                                    _ => format_ui_scale(s.ui_scale),
                                };
                                let r = row.control;
                                fill(&mut rgba, w, h, r.x, r.y, r.x + r.w, r.y + r.h, [255, 255, 255, 60]);
                                let caret = if editing { "|" } else { "" };
                                text_centered(&mut rgba, w, h, font, cache, 50.0 * k, k, r, &format!("{text}{caret}"), WHITE);
                            }
                            Kind::Dropdown => {
                                let r = row.control;
                                fill(&mut rgba, w, h, r.x, r.y, r.x + r.w, r.y + r.h, [255, 255, 255, 60]);
                                let name = if s.language_code.starts_with("ru") { "Русский" } else { "English" };
                                let px = fit_px(font, cache, name, 41.95 * k, r.w - 40.0 * k, k);
                                draw_text(&mut rgba, w, h, font, cache, px, r.x + 12.0 * k, r.y + (r.h - px) / 2.0, name, WHITE);
                                triangle_down(&mut rgba, w, h, Rect { x: r.x + r.w - 30.0 * k, y: r.y + r.h / 2.0 - 6.0 * k, w: 18.0 * k, h: 12.0 * k }, WHITE);
                            }
                            Kind::Slider { min, max, .. } => {
                                slider_box(&mut rgba, w, h, row.control, row.item, s, min, max, k);
                                if let Some((count, right)) = row.count {
                                    count_text(&mut rgba, w, h, font, cache, count, right, &slider_text(row.item, s), k);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    Some(ChatBitmap { width: win_w, height: win_h, rgba })
}

/// Toggle: a grey box with the digit "1" or "0" in it (the original's `Checkmark` text).
#[allow(clippy::too_many_arguments)]
fn toggle_box(rgba: &mut [u8], w: usize, h: usize, r: Rect, on: bool, k: f32, font: &Font, cache: &mut GlyphCache) {
    fill(rgba, w, h, r.x, r.y, r.x + r.w, r.y + r.h, [255, 255, 255, 140]);
    text_centered(rgba, w, h, font, cache, 70.0 * k, k, r, if on { "1" } else { "0" }, WHITE);
}

/// Slider track (thin white bar) and round white handle at the current value.
#[allow(clippy::too_many_arguments)]
fn slider_box(rgba: &mut [u8], w: usize, h: usize, track: Rect, item: Item, s: &GameSettings, min: f32, max: f32, k: f32) {
    let mid = track.y + track.h / 2.0;
    fill(rgba, w, h, track.x, mid - 4.0 * k, track.x + track.w, mid + 4.0 * k, [255, 255, 255, 230]);
    let t = ((slider_number(item, s) - min) / (max - min)).clamp(0.0, 1.0);
    let hx = track.x + track.w * t;
    let d = 24.0 * k;
    round_rect(rgba, w, h, Rect { x: hx - d / 2.0, y: mid - d / 2.0, w: d, h: d }, d / 2.0, WHITE);
}

/// Value text, underlined like the original's `Count` labels; "No limit" wraps onto two lines.
#[allow(clippy::too_many_arguments)]
fn count_text(rgba: &mut [u8], w: usize, h: usize, font: &Font, cache: &mut GlyphCache, count: Rect, right: bool, text: &str, k: f32) {
    let px = 53.25 * k;
    let lines: Vec<String> = if text == "No limit" { vec!["No".into(), "limit".into()] } else { vec![text.to_string()] };
    let ascent = font.horizontal_line_metrics(px).map(|m| m.ascent).unwrap_or(px * 0.8);
    let line_h = px * 1.1;
    let block_top = count.y + (count.h - line_h * lines.len() as f32) / 2.0;
    for (i, line) in lines.iter().enumerate() {
        let tw = cache.advance(font, line, px);
        let x = if right { count.x + count.w - tw } else { count.x + (count.w - tw) / 2.0 };
        let top = block_top + line_h * i as f32;
        draw_text(rgba, w, h, font, cache, px, x, top, line, WHITE);
        let under_y = (top + ascent + 3.0 * k).round();
        fill(rgba, w, h, x, under_y, x + tw, under_y + 2.0 * k, WHITE);
    }
}

/// Small downward triangle (dropdown arrow).
fn triangle_down(rgba: &mut [u8], w: usize, h: usize, r: Rect, color: [u8; 4]) {
    let rows = r.h.ceil().max(1.0) as usize;
    for i in 0..rows {
        let t = i as f32 / rows as f32;
        let half = r.w / 2.0 * (1.0 - t);
        let cx = r.x + r.w / 2.0;
        let y = r.y + i as f32;
        fill(rgba, w, h, cx - half, y, cx + half, y + 1.0, color);
    }
}

/// Copies an icon of the UI atlas into `dst` with nearest-neighbour scaling (pixel art stays sharp).
pub fn draw_icon(rgba: &mut [u8], w: usize, h: usize, icons: &IconAtlas, (ix, iy, iw, ih): (usize, usize, usize, usize), dst: Rect) {
    // Unity sprite rects count rows from the bottom of the atlas; the exported PNG counts from the top
    let top = icons.h - iy - ih;
    let (dw, dh) = (dst.w.max(1.0) as usize, dst.h.max(1.0) as usize);
    for dy in 0..dh {
        for dx in 0..dw {
            let (px, py) = (dst.x as usize + dx, dst.y as usize + dy);
            if px >= w || py >= h {
                continue;
            }
            let sx = ix + (dx * iw / dw).min(iw - 1);
            let sy = top + (dy * ih / dh).min(ih - 1);
            let si = (sy * icons.w + sx) * 4;
            let a = icons.rgba[si + 3];
            if a == 0 {
                continue;
            }
            let c = [icons.rgba[si], icons.rgba[si + 1], icons.rgba[si + 2], a];
            fill(rgba, w, h, px as f32, py as f32, px as f32 + 1.0, py as f32 + 1.0, c);
        }
    }
}

/// Filled rectangle with rounded corners of radius `rad`.
pub fn round_rect(rgba: &mut [u8], w: usize, h: usize, r: Rect, rad: f32, color: [u8; 4]) {
    let (x0, y0, x1, y1) = (r.x.max(0.0) as usize, r.y.max(0.0) as usize, (r.x + r.w).ceil().min(w as f32) as usize, (r.y + r.h).ceil().min(h as f32) as usize);
    for y in y0..y1 {
        for x in x0..x1 {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            // max/min instead of clamp: a circle has rad == w / 2, where the bounds can cross by rounding
            let cx = px.max(r.x + rad).min(r.x + r.w - rad);
            let cy = py.max(r.y + rad).min(r.y + r.h - rad);
            if (px - cx).hypot(py - cy) <= rad {
                let i = (y * w + x) * 4;
                rgba[i..i + 4].copy_from_slice(&color);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings_items(cat: Category, s: &GameSettings) -> Vec<(Item, Rect)> {
        hit_items(&Menu { screen: Some(Screen::Settings), category: cat, ..Default::default() }, s, 1920.0 / 0.8, 1080.0 / 0.8)
    }

    #[test]
    fn pause_buttons_are_stacked_like_the_original() {
        let items = hit_items(&Menu { screen: Some(Screen::Pause), ..Default::default() }, &GameSettings::default(), 1920.0 / 0.8, 1080.0 / 0.8);
        let ys: Vec<f32> = items.iter().map(|(_, r)| r.y + r.h / 2.0).collect();
        // four buttons 88 apart at the reference scale: Resume, Settings, Guide, Save & Exit
        assert_eq!(items.len(), 4);
        assert!(ys.windows(2).all(|p| (p[1] - p[0] - 88.0).abs() < 0.01), "{ys:?}");
        assert_eq!(items[0].0, Item::Resume);
        assert_eq!(items[2].0, Item::Guide);
    }

    #[test]
    fn game_tab_has_every_row_of_the_original() {
        let names: Vec<&str> = rows(Category::Game, 1920.0, 0.8).iter().map(|r| r.label).collect();
        assert_eq!(
            names,
            ["Fullscreen", "Vertical Sync", "FPS Limit", "Draw Distance", "Pre-generated Area", "Wait All Chunks", "Grass Draw Distance", "Structures Draw Distance", "NPC Draw Distance", "Fog", "UI Scale", "Music Panel", "Language"]
        );
    }

    #[test]
    fn sound_tab_has_the_four_volumes() {
        let names: Vec<&str> = rows(Category::Sound, 1920.0, 0.8).iter().map(|r| r.label).collect();
        assert_eq!(names, ["Total volume", "UI volume", "Game volume", "Music volume"]);
    }

    #[test]
    fn rust_tab_has_the_custom_draw_distance_field() {
        let names: Vec<&str> = rows(Category::Rust, 1920.0, 0.8).iter().map(|r| r.label).collect();
        assert_eq!(names, ["Custom Draw Distance", "Camera Far Plane", "Chunk Fade-In"]);
    }

    #[test]
    fn controls_tab_lists_bindings_and_reset() {
        let v = settings_items(Category::Controls, &GameSettings::default());
        assert!(v.iter().any(|(i, _)| *i == Item::Reset));
        assert_eq!(v.iter().filter(|(i, _)| matches!(i, Item::Binding(_))).count(), BINDINGS.len());
    }

    #[test]
    fn tabs_are_always_present() {
        let v = settings_items(Category::Sound, &GameSettings::default());
        assert_eq!(v.iter().filter(|(i, _)| matches!(i, Item::Tab(_))).count(), 4);
    }

    #[test]
    fn slider_values_round_to_the_steps() {
        let s = GameSettings::default();
        let (w, h) = (1920.0, 1080.0);
        let (_, _, _, track) = slider_track(Item::Grass, &s, w, h).unwrap();
        let v = slider_value(Item::Grass, &s, w, h, track.x + track.w * 0.37).unwrap();
        assert!((v - 0.4).abs() < 1e-6);
        let (_, _, _, track) = slider_track(Item::Draw, &s, w, h).unwrap();
        assert_eq!(slider_value(Item::Draw, &s, w, h, track.x - 100.0).unwrap(), 2.0);
    }

    #[test]
    fn ui_scale_text_matches_the_original_format() {
        assert_eq!(format_ui_scale(0.8), "0.8");
        assert_eq!(format_ui_scale(1.0), "1");
        assert_eq!(format_ui_scale(0.35), "0.35");
    }

    #[test]
    fn fps_text_says_no_limit_at_the_top() {
        let mut s = GameSettings::default();
        assert_eq!(slider_text(Item::Fps, &s), "No limit");
        s.fps_limit = 60;
        assert_eq!(slider_text(Item::Fps, &s), "60");
    }
}
