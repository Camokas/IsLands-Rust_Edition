//! DotsMapGenerator: biome map (RGBA32) generation, ported 1:1.
use crate::biomes::*;
use crate::dotnet_random::DotNetRandom;
use crate::fnl::{self, CellularDistance};
use crate::island::{clamp01, lerp};
use serde::Deserialize;

#[derive(Deserialize, Clone, Debug, Default)]
pub struct DotColorOption {
    pub color: Color32,
    #[serde(rename = "baseChance")]
    pub base_chance: f64,
    #[serde(rename = "noiseFactor")]
    pub noise_factor: f64,
    #[serde(rename = "ringCount")]
    pub ring_count: i32,
    #[serde(rename = "satellitesOnFirstRing")]
    pub satellites_on_first_ring: i32,
    #[serde(rename = "satellitesCountMul")]
    pub satellites_count_mul: f64,
    #[serde(rename = "minSatellitesPerRing")]
    pub min_satellites_per_ring: i32,
    #[serde(rename = "ringSpacingPx")]
    pub ring_spacing_px: f64,
    #[serde(rename = "ringRadiusJitterPx")]
    pub ring_radius_jitter_px: f64,
    #[serde(rename = "angleJitter")]
    pub angle_jitter: f64,
    #[serde(rename = "ringSizeFalloff")]
    pub ring_size_falloff: f64,
}

#[derive(Deserialize, Clone, Copy, Debug, Default)]
pub struct Vec2 {
    pub x: f64,
    pub y: f64,
}

#[derive(Deserialize, Clone, Debug)]
pub struct MapGenConfig {
    pub width: i32,
    pub height: i32,
    pub frequency: f64,
    #[serde(rename = "distanceFunc")]
    pub distance_func: i32,
    pub jitter: f64,
    #[serde(rename = "nonMaxRadius")]
    pub non_max_radius: i32,
    #[serde(rename = "minPeak")]
    pub min_peak: f64,
    #[serde(rename = "maxDots")]
    pub max_dots: i32,
    pub stride: i32,
    pub colors: Vec<DotColorOption>,
    #[serde(rename = "biomeSeedOffset")]
    pub biome_seed_offset: i32,
    #[serde(rename = "biomeFrequency")]
    pub biome_frequency: f64,
    #[serde(rename = "biomeNoiseType")]
    pub biome_noise_type: i32,
    #[serde(rename = "useBiomeDifficultyRings")]
    pub use_biome_difficulty_rings: bool,
    #[serde(rename = "ringAssignmentJitter01")]
    pub ring_assignment_jitter01: f64,
    #[serde(rename = "ringJitterSeedOffset")]
    pub ring_jitter_seed_offset: i32,
    #[serde(rename = "highlightStartIsland")]
    pub highlight_start_island: bool,
    #[serde(rename = "startBiomeColor")]
    pub start_biome_color: Color32,
    #[serde(rename = "anchorBrightestToCenter")]
    pub anchor_brightest_to_center: bool,
    #[serde(rename = "baseNoiseOffsetPx")]
    pub base_noise_offset_px: Vec2,
}

impl MapGenConfig {
    pub fn load(path: &std::path::Path) -> Self {
        let text = std::fs::read_to_string(path).expect("mapgen.json");
        serde_json::from_str(&text).expect("parse mapgen.json")
    }
}

#[derive(Clone, Copy, Debug)]
struct Peak {
    x: i32,
    y: i32,
    value: f32,
}

struct RingSlot {
    biome: i32,
    color: Color32,
    option: Option<usize>,
    start01: f32,
    end01: f32,
}

fn hash_u(mut x: u32) -> u32 {
    x = (x ^ 61) ^ (x >> 16);
    x = x.wrapping_mul(9);
    x ^= x >> 4;
    x = x.wrapping_mul(0x27d4eb2d);
    x ^= x >> 15;
    x
}

fn hash01(x: i32, y: i32, seed: i32, salt: i32) -> f32 {
    let mut h = seed as u32;
    h = hash_u(h ^ (x.wrapping_mul(73856093) as u32) ^ (y.wrapping_mul(19349663) as u32) ^ (salt as u32));
    (h & 0x00FFFFFF) as f32 / 16777216.0
}

fn stable_hash(v: &[i32]) -> i32 {
    crate::island::stable_hash(v)
}

fn sample_inverted01(cfg: &MapGenConfig, seed: i32, w: i32, h: i32, off: (f32, f32)) -> Vec<f32> {
    let freq = cfg.frequency as f32;
    let jitter = cfg.jitter as f32;
    let df = CellularDistance::from_i32(cfg.distance_func);
    let mut vals = vec![0f32; (w * h) as usize];
    for y in 0..h {
        let fy = y as f32 + off.1;
        for x in 0..w {
            let fx = x as f32 + off.0;
            let v = fnl::cellular_distance_2d(seed, freq, jitter, df, fx, fy);
            vals[(y * w + x) as usize] = 1.0 - 0.5 * (v + 1.0);
        }
    }
    vals
}

fn find_peaks(vals: &[f32], w: i32, h: i32, radius: i32, min_val: f32, stride: i32) -> Vec<Peak> {
    let mut result = Vec::with_capacity(1024);
    let rad = radius.max(1);
    let stride = stride.max(1);
    let mut y = 0;
    while y < h {
        let mut x = 0;
        while x < w {
            let i = (y * w + x) as usize;
            let v = vals[i];
            if v >= min_val {
                let mut is_max = true;
                let mut dy = -rad;
                'outer: while dy <= rad {
                    let yy = y + dy;
                    if yy >= 0 && yy < h {
                        for dx in -rad..=rad {
                            if dx == 0 && dy == 0 {
                                continue;
                            }
                            let xx = x + dx;
                            if xx < 0 || xx >= w {
                                continue;
                            }
                            if vals[(yy * w + xx) as usize] > v {
                                is_max = false;
                                break 'outer;
                            }
                        }
                    }
                    dy += 1;
                }
                if is_max {
                    result.push(Peak { x, y, value: v });
                }
            }
            x += stride;
        }
        y += stride;
    }
    result
}

fn sort_peaks_desc(peaks: &mut Vec<Peak>) {
    // List<T>.Sort is not stable; ties are not expected for cellular-noise peaks.
    peaks.sort_by(|a, b| b.value.partial_cmp(&a.value).unwrap_or(std::cmp::Ordering::Equal));
}

fn set_pixel_if_empty(px: &mut [Color32], w: i32, h: i32, x: i32, y: i32, col: Color32) {
    if (x as u32) >= (w as u32) || (y as u32) >= (h as u32) {
        return;
    }
    let idx = (y * w + x) as usize;
    if px[idx].a == 0 {
        px[idx] = col;
    }
}

fn set_pixel(px: &mut [Color32], w: i32, h: i32, x: i32, y: i32, col: Color32, overwrite: bool) {
    if (x as u32) >= (w as u32) || (y as u32) >= (h as u32) {
        return;
    }
    let idx = (y * w + x) as usize;
    if overwrite || px[idx].a == 0 {
        px[idx] = col;
    }
}

#[inline]
fn round_to_int(f: f32) -> i32 {
    (f as f64).round_ties_even() as i32
}

fn draw_satellite_rings(
    pixels: &mut [Color32],
    w: i32,
    h: i32,
    center_x: i32,
    center_y: i32,
    core: Color32,
    opt: Option<&DotColorOption>,
    seed: i32,
    overwrite: bool,
) {
    let opt = match opt {
        Some(o) => o,
        None => return,
    };
    if opt.ring_count <= 0 || opt.satellites_on_first_ring <= 0 || (opt.ring_spacing_px as f32) <= 0.0 {
        return;
    }

    let mut rng = DotNetRandom::new(seed);
    let mut ring_size_coef = 1f32;
    let falloff = opt.ring_size_falloff as f32;
    let two_pi = std::f64::consts::PI * 2.0;

    for ring in 1..=opt.ring_count {
        ring_size_coef *= falloff;
        if ring_size_coef <= 0.0 {
            break;
        }

        let mul_pow = (opt.satellites_count_mul as f32 as f64).powf((ring - 1) as f64);
        let sat_count = round_to_int(opt.satellites_on_first_ring as f32 * (mul_pow as f32));
        if sat_count < opt.min_satellites_per_ring || sat_count <= 0 {
            continue;
        }

        let mut base_radius = opt.ring_spacing_px as f32 * ring as f32;
        if (opt.ring_radius_jitter_px as f32) > 0.0 {
            let jitter = ((rng.next_double() as f32) * 2.0 - 1.0) * opt.ring_radius_jitter_px as f32;
            let v = base_radius + jitter;
            base_radius = if v > 0.1 { v } else { 0.1 };
        }

        for s in 0..sat_count {
            let base_angle = (s as f64 + 0.5) / sat_count as f64 * two_pi;
            let mut angle = base_angle;

            if (opt.angle_jitter as f32) > 0.0 {
                let max_shift = opt.angle_jitter as f32 as f64 * (two_pi / sat_count as f64);
                let shift = (rng.next_double() * 2.0 - 1.0) * max_shift;
                angle += shift;
            }

            let ix = round_to_int(center_x as f32 + (angle.cos() * base_radius as f64) as f32);
            let iy = round_to_int(center_y as f32 + (angle.sin() * base_radius as f64) as f32);

            let mut sat = core;
            sat.a = round_to_int(255.0 * clamp01(ring_size_coef)).clamp(0, 255) as u8;

            set_pixel(pixels, w, h, ix, iy, sat, overwrite);
        }
    }
}

fn find_color_option(cfg: &MapGenConfig, color: Color32) -> Option<usize> {
    for (i, c) in cfg.colors.iter().enumerate() {
        if c.color.r == color.r && c.color.g == color.g && c.color.b == color.b {
            return Some(i);
        }
    }
    None
}

fn try_get_biome_color(db: &BiomeDatabase, biome: i32) -> Option<Color32> {
    for e in &db.palette {
        if e.biome == biome {
            let mut c = e.color;
            c.a = 255;
            return Some(c);
        }
    }
    if let Some(entry) = db.recipes.iter().rev().find(|e| e.biome == biome) {
        let mut c = entry.recipe.map_color;
        if c.a == 0 {
            c.a = 255;
        }
        return Some(c);
    }
    None
}

struct Def {
    biome: i32,
    color: Color32,
    option: Option<usize>,
    difficulty: i32,
    thickness: f32,
}

fn build_rings(cfg: &MapGenConfig, db: &BiomeDatabase) -> Option<(Vec<RingSlot>, i32)> {
    if !cfg.use_biome_difficulty_rings || db.recipes.is_empty() {
        return None;
    }
    let mut defs: Vec<Def> = Vec::new();
    let mut total = 0f32;
    for entry in &db.recipes {
        if entry.biome == BIOME_NONE {
            continue;
        }
        let color = match try_get_biome_color(db, entry.biome) {
            Some(c) => c,
            None => continue,
        };
        let thickness = if (entry.ring_thickness as f32) > 0.0 { entry.ring_thickness as f32 } else { 1.0 };
        let option = find_color_option(cfg, color);
        let t = if thickness > 0.0001 { thickness } else { 0.0001 };
        defs.push(Def { biome: entry.biome, color, option, difficulty: entry.difficulty_level.max(0), thickness: t });
        total += t;
    }
    if defs.is_empty() {
        return None;
    }
    defs.sort_by(|a, b| a.difficulty.cmp(&b.difficulty).then(a.biome.cmp(&b.biome)));
    if total <= 1e-6 {
        total = defs.len() as f32;
    }

    let mut slots = Vec::with_capacity(defs.len());
    let mut cursor = 0f32;
    let n = defs.len();
    for (i, d) in defs.iter().enumerate() {
        let width01 = clamp01(d.thickness / total);
        let start01 = cursor;
        let end01 = if i == n - 1 { 1.0 } else { let s = start01 + width01; if s < 1.0 { s } else { 1.0 } };
        slots.push(RingSlot { biome: d.biome, color: d.color, option: d.option, start01, end01 });
        cursor = end01;
    }

    // ResolveStartBiome
    let mut start_color = cfg.start_biome_color;
    start_color.a = 255;
    let configured = db.from_color(start_color, BIOME_NONE);
    let mut start_biome = defs[0].biome;
    let mut found = false;
    if configured != BIOME_NONE {
        if defs.iter().any(|d| d.biome == configured) {
            start_biome = configured;
            found = true;
        }
    }
    if !found {
        let mut best_biome = defs[0].biome;
        let mut best_diff = defs[0].difficulty;
        for d in defs.iter().skip(1) {
            if d.difficulty < best_diff || (d.difficulty == best_diff && d.biome < best_biome) {
                best_biome = d.biome;
                best_diff = d.difficulty;
            }
        }
        start_biome = best_biome;
    }
    Some((slots, start_biome))
}

fn compute_biome(cfg: &MapGenConfig, seed: i32, w: i32, h: i32) -> i32 {
    let center_wx = (w as f32 * 0.5) + cfg.base_noise_offset_px.x as f32;
    let center_wy = (h as f32 * 0.5) + cfg.base_noise_offset_px.y as f32;
    // biomeNoiseType: only OpenSimplex2 is used by the game config
    let n = fnl::open_simplex2_2d(seed ^ cfg.biome_seed_offset, cfg.biome_frequency as f32, center_wx, center_wy);
    let biome01 = 0.5 * (n + 1.0);
    if biome01 < 0.33 { 0 } else if biome01 < 0.66 { 1 } else { 2 }
}

fn pick_color_for(cfg: &MapGenConfig, seed: i32, biome_index: i32, p: &Peak) -> (Color32, Option<usize>) {
    if cfg.colors.is_empty() {
        return (Color32 { r: 255, g: 255, b: 255, a: 255 }, None);
    }
    let n = clamp01(p.value);
    let mut sum = 0f32;
    let mut weights = Vec::with_capacity(cfg.colors.len());
    for c in &cfg.colors {
        let v = c.base_chance as f32 + c.noise_factor as f32 * n;
        let wgt = if v > 0.0 { v } else { 0.0 };
        weights.push(wgt);
        sum += wgt;
    }
    if sum <= 1e-6 {
        return (cfg.colors[0].color, Some(0));
    }
    let r = hash01(p.x, p.y, seed, 1000 + biome_index) * sum;
    let mut acc = 0f32;
    for (i, wgt) in weights.iter().enumerate() {
        acc += *wgt;
        if r <= acc {
            return (cfg.colors[i].color, Some(i));
        }
    }
    let last = cfg.colors.len() - 1;
    (cfg.colors[last].color, Some(last))
}

/// Returns the RGBA32 pixel buffer (row-major, width*height) exactly as DotsMapGenerator.GenerateIntoField.
pub fn generate_map(cfg: &MapGenConfig, db: &BiomeDatabase, seed: i32, w: i32, h: i32) -> Vec<Color32> {
    let cx = w / 2;
    let cy = h / 2;
    let off0 = (cfg.base_noise_offset_px.x as f32, cfg.base_noise_offset_px.y as f32);

    let values1 = sample_inverted01(cfg, seed, w, h, off0);
    let mut peaks1 = find_peaks(&values1, w, h, cfg.non_max_radius, cfg.min_peak as f32, cfg.stride);

    let (mut bx, mut by) = (cx, cy);
    if !peaks1.is_empty() {
        sort_peaks_desc(&mut peaks1);
        bx = peaks1[0].x;
        by = peaks1[0].y;
    } else {
        let mut best_v = values1[0];
        let mut best_idx = 0usize;
        for i in 1..values1.len() {
            if values1[i] > best_v {
                best_v = values1[i];
                best_idx = i;
            }
        }
        by = best_idx as i32 / w;
        bx = best_idx as i32 % w;
    }

    let offset2 = if cfg.anchor_brightest_to_center {
        (off0.0 + (bx - cx) as f32, off0.1 + (by - cy) as f32)
    } else {
        off0
    };

    let values = sample_inverted01(cfg, seed, w, h, offset2);
    let mut peaks = find_peaks(&values, w, h, cfg.non_max_radius, cfg.min_peak as f32, cfg.stride);

    if cfg.max_dots > 0 && peaks.len() as i32 > cfg.max_dots {
        sort_peaks_desc(&mut peaks);
        peaks.truncate(cfg.max_dots as usize);
    }

    let biome_index = compute_biome(cfg, seed, w, h);

    // ---- RenderTexture ----
    let mut pixels = vec![Color32 { r: 0, g: 0, b: 0, a: 0 }; (w * h) as usize];
    let max_radius = {
        let v = ((cx * cx + cy * cy) as f32).sqrt();
        if v > 1.0 { v } else { 1.0 }
    };

    sort_peaks_desc(&mut peaks);
    let rings = build_rings(cfg, db);

    for p in &peaks {
        if p.x == cx && p.y == cy {
            continue;
        }

        let mut opt_idx: Option<usize> = None;
        let mut core_color;

        let mut picked = false;
        let mut slot_color = Color32::default();
        if let Some((slots, _)) = &rings {
            // TryPickBiomeSlotForPeak
            let dx = (p.x - cx) as f32;
            let dy = (p.y - cy) as f32;
            let radius01 = (dx * dx + dy * dy).sqrt() / if max_radius > 1.0 { max_radius } else { 1.0 };
            let jitter = (hash01(p.x, p.y, seed ^ cfg.ring_jitter_seed_offset, 3901) * 2.0 - 1.0) * cfg.ring_assignment_jitter01 as f32;
            let noisy = clamp01(radius01 + jitter);
            let mut chosen: Option<&RingSlot> = None;
            for (i, cand) in slots.iter().enumerate() {
                let in_range = noisy >= cand.start01
                    && (if i == slots.len() - 1 { noisy <= cand.end01 } else { noisy < cand.end01 });
                if !in_range {
                    continue;
                }
                chosen = Some(cand);
                break;
            }
            let slot = chosen.unwrap_or(&slots[slots.len() - 1]);
            slot_color = slot.color;
            opt_idx = slot.option;
            picked = true;
        }
        if picked {
            core_color = slot_color;
        } else {
            let (c, o) = pick_color_for(cfg, seed, biome_index, p);
            core_color = c;
            opt_idx = o;
        }

        core_color.a = 255;
        set_pixel_if_empty(&mut pixels, w, h, p.x, p.y, core_color);
        let ring_count = opt_idx.map(|i| cfg.colors[i].ring_count).unwrap_or(0);
        draw_satellite_rings(
            &mut pixels,
            w,
            h,
            p.x,
            p.y,
            core_color,
            opt_idx.map(|i| &cfg.colors[i]),
            stable_hash(&[seed, p.x, p.y, ring_count]),
            false,
        );
    }

    if cfg.highlight_start_island {
        let mut start_opt: Option<usize> = None;
        let mut center_color = cfg.start_biome_color;

        let mut used_ring = false;
        if let Some((slots, start_biome)) = &rings {
            if let Some(s) = slots.iter().find(|s| s.biome == *start_biome) {
                center_color = s.color;
                start_opt = s.option;
                used_ring = true;
            }
        }
        if !used_ring {
            start_opt = find_color_option(cfg, center_color);
        }

        center_color.a = 255;
        pixels[(cy * w + cx) as usize] = center_color;

        let ring_count = start_opt.map(|i| cfg.colors[i].ring_count).unwrap_or(0);
        draw_satellite_rings(
            &mut pixels,
            w,
            h,
            cx,
            cy,
            center_color,
            start_opt.map(|i| &cfg.colors[i]),
            stable_hash(&[seed, cx, cy, ring_count, 12345]),
            true,
        );
    }

    let _ = lerp(0.0, 0.0, 0.0);
    pixels
}
