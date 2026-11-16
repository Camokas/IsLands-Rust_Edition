//! ChunkManager.GenerateBlocksParallelCPU ported to Rust (vertical-band islands; no 3D detail layers exist in the game data).
use crate::fnl::open_simplex2_2d;
use crate::island::{clamp01, lerp, Island};

pub const WIDTH: usize = 16;
pub const HEIGHT: usize = 256;
pub const DEPTH: usize = 16;
pub const VOLUME: usize = WIDTH * HEIGHT * DEPTH;

#[inline(always)]
pub fn index_of(x: usize, y: usize, z: usize) -> usize {
    ((z * HEIGHT) + y) * WIDTH + x
}

#[inline(always)]
fn mag(x: f32, y: f32, z: f32) -> f32 {
    ((x * x + y * y + z * z) as f64).sqrt() as f32
}

#[inline(always)]
fn inverse_lerp(a: f32, b: f32, v: f32) -> f32 {
    if a != b { clamp01((v - a) / (b - a)) } else { 0.0 }
}

#[inline(always)]
fn mix_noise01(wx: i32, wy: i32, wz: i32, seed: i32) -> f32 {
    let mut h: u32 = 2166136261;
    h = (h ^ (wx.wrapping_mul(73856093) as u32)).wrapping_mul(16777619);
    h = (h ^ (wy.wrapping_mul(19349663) as u32)).wrapping_mul(16777619);
    h = (h ^ (wz.wrapping_mul(83492791) as u32)).wrapping_mul(16777619);
    h ^= seed as u32;
    (h & 0x00FFFFFF) as f32 / 16777216.0
}

const CAP_TOP_SURFACE_ONLY: i32 = 1;
const CAP_BOTTOM_ONLY: i32 = 2;
const STONE: u8 = 3;

#[derive(Clone, Copy)]
struct TB {
    shift: f32,
    core_min: f32,
    core_max: f32,
    fade_min: f32,
    fade_max: f32,
    priority: i32,
    cap_rule: i32,
    block: u8,
}

/// IslandData.GetBlockTypeByVerticalBands for an island that has vertical bands (and no layers / bands).
/// `tab` holds, in band order, only the bands whose column noise passes the mask threshold.
#[inline(always)]
fn block_by_vbands(isl: &Island, tab: &[TB], h: f32, is_surface: bool) -> u8 {
    let n = isl.vbands.len();
    if n == 0 {
        // GetBlockTypeByBands -> GetBlockType -> layers.Length == 0 -> Air
        return 0;
    }

    let mut best_blk: i32 = -1;
    let mut best_score = -1f32;
    let mut best_prio = i32::MIN;

    for b in tab {
        if b.cap_rule == CAP_TOP_SURFACE_ONLY && !is_surface { continue; }
        if b.cap_rule == CAP_BOTTOM_ONLY && is_surface { continue; }

        let h_shifted = clamp01(h + b.shift);

        let s;
        if h_shifted >= b.core_min && h_shifted <= b.core_max {
            s = 1.0;
        } else if h_shifted >= b.fade_min && h_shifted <= b.fade_max {
            let mut t = inverse_lerp(b.fade_min, b.fade_max, h_shifted);
            t = t * t * (3.0 - 2.0 * t);
            s = 1.0 - t;
        } else {
            s = 0.0;
        }

        if s <= 0.001 { continue; }

        if s > best_score + 1e-4 || ((s - best_score).abs() <= 1e-4 && b.priority > best_prio) {
            best_blk = b.block as i32;
            best_score = s;
            best_prio = b.priority;
        }
    }

    if best_blk != -1 {
        return best_blk as u8;
    }

    let mut near: i32 = -1;
    let mut near_dist = f32::MAX;
    let mut near_prio = i32::MIN;
    for i in 0..n {
        let b = &isl.vbands[i];
        if b.cap_rule == CAP_TOP_SURFACE_ONLY && !is_surface { continue; }
        if b.cap_rule == CAP_BOTTOM_ONLY && is_surface { continue; }

        let target = if h < b.core_min { b.core_min } else if h > b.core_max { b.core_max } else { h };
        let d = (h - target).abs();
        if d < near_dist - 1e-6 || ((d - near_dist).abs() <= 1e-6 && b.priority > near_prio) {
            near = i as i32;
            near_dist = d;
            near_prio = b.priority;
        }
    }
    if near != -1 {
        return isl.vbands[near as usize].block;
    }
    STONE
}

pub struct ChunkScratch {
    bb: Vec<[f32; 6]>,
    col: Vec<f32>, // per island: rEff, px, pz
    tab: Vec<TB>,
    ntab: Vec<usize>,
    hy: Vec<f32>,
    vb_off: Vec<usize>,
    act: Vec<(u32, i32, i32)>,
}

impl ChunkScratch {
    pub fn new() -> Self {
        ChunkScratch { bb: Vec::new(), col: Vec::new(), tab: Vec::new(), ntab: Vec::new(), hy: Vec::new(), vb_off: Vec::new(), act: Vec::new() }
    }
}

/// Generates the block types of one chunk. `islands` are the islands containing the chunk (creation order).
/// Returns has_any_solid. `types` must have VOLUME entries and is fully overwritten.
pub fn generate_chunk(islands: &[&Island], cx: i32, cz: i32, world_seed: i32, types: &mut [u8], scratch: &mut ChunkScratch) -> bool {
    debug_assert!(types.len() == VOLUME);
    for t in types.iter_mut() {
        *t = 0;
    }
    let n = islands.len();
    if n == 0 {
        return false;
    }
    let base_x = cx * WIDTH as i32;
    let base_z = cz * DEPTH as i32;

    scratch.bb.clear();
    let mut y_start = HEIGHT as i32;
    let mut y_end: i32 = -1;
    for isl in islands {
        let ex = isl.max_radius * isl.scale[0].abs();
        let ey = isl.max_radius * isl.scale[1].abs();
        let ez = isl.max_radius * isl.scale[2].abs();
        let lx = isl.center[0] - ex;
        let hx = isl.center[0] + ex;
        let ly = isl.center[1] - ey;
        let hy = isl.center[1] + ey;
        let lz = isl.center[2] - ez;
        let hz = isl.center[2] + ez;
        scratch.bb.push([lx, hx, ly, hy, lz, hz]);

        let local_y_min = (ly.floor() as i32).clamp(0, HEIGHT as i32 - 1);
        let local_y_max = (hy.ceil() as i32).clamp(0, HEIGHT as i32 - 1);
        if local_y_max < local_y_min {
            continue;
        }
        if local_y_min < y_start { y_start = local_y_min; }
        if local_y_max > y_end { y_end = local_y_max; }
    }
    if y_end < y_start {
        return false;
    }

    scratch.col.resize(3 * n, 0.0);
    scratch.vb_off.clear();
    let mut total_vb = 0usize;
    for isl in islands {
        scratch.vb_off.push(total_vb);
        total_vb += isl.vbands.len();
    }
    scratch.hy.clear();
    scratch.hy.resize(n * HEIGHT, 0.0);
    for (i, isl) in islands.iter().enumerate() {
        for y in y_start..=y_end {
            let mut qy = (y as f32) - isl.center[1];
            qy /= isl.scale[1];
            scratch.hy[i * HEIGHT + y as usize] = clamp01((qy + isl.radius) / (2.0 * { let m = 1e-4_f32; if m > isl.radius { m } else { isl.radius } }));
        }
    }
    scratch.tab.clear();
    scratch.tab.resize(total_vb, TB { shift: 0.0, core_min: 0.0, core_max: 0.0, fade_min: 0.0, fade_max: 0.0, priority: 0, cap_rule: 0, block: 0 });
    scratch.ntab.resize(n, usize::MAX);
    let mut any_solid = false;

    for x in 0..WIDTH {
        let wx = base_x + x as i32;
        let fwx = wx as f32;
        for z in 0..DEPTH {
            let wz = base_z + z as i32;
            let fwz = wz as f32;

            // y-independent part of SignedDistance
            scratch.act.clear();
            let mut u_lo = i32::MAX;
            let mut u_hi = i32::MIN;
            for (i, isl) in islands.iter().enumerate() {
                let bb = &scratch.bb[i];
                if fwx < bb[0] || fwx > bb[1] || fwz < bb[4] || fwz > bb[5] {
                    continue;
                }
                let mut px = fwx - isl.center[0];
                let mut pz = fwz - isl.center[2];
                px /= isl.scale[0];
                pz /= isl.scale[2];
                let n_shape = if isl.has_shape { open_simplex2_2d(isl.shape_seed, isl.shape_freq, px, pz) } else { 0.0 };
                let r_eff = isl.radius * (1.0 + isl.shape_warp * n_shape);
                scratch.col[i * 3] = r_eff;
                scratch.col[i * 3 + 1] = px;
                scratch.col[i * 3 + 2] = pz;

                // integer y range allowed by the bounding box and chunk y range
                let ymin = (bb[2].ceil() as i32).max(y_start);
                let ymax = (bb[3].floor() as i32).min(y_end);
                if ymin > ymax {
                    continue;
                }
                let (cy, sy) = (isl.center[1], isl.scale[1]);
                let sdf_at = |y: i32| -> f32 {
                    let mut py = (y as f32) - cy;
                    py /= sy;
                    r_eff - mag(px, py, pz) + 0.0
                };
                // sdf is monotone in |y - cy|; peak is at floor/ceil of cy (clamped).
                let f = cy.floor();
                let c = cy.ceil();
                let a0 = if f < ymin as f32 { ymin } else if f > ymax as f32 { ymax } else { f as i32 };
                let a1 = if c < ymin as f32 { ymin } else if c > ymax as f32 { ymax } else { c as i32 };
                let anchor = if sdf_at(a0) > 0.0 { a0 } else if sdf_at(a1) > 0.0 { a1 } else { continue };
                // largest y >= anchor with sdf > 0
                let (mut lo, mut hi) = (anchor, ymax);
                while lo < hi {
                    let mid = lo + (hi - lo + 1) / 2;
                    if sdf_at(mid) > 0.0 { lo = mid } else { hi = mid - 1 }
                }
                let yhi = lo;
                let (mut lo, mut hi) = (ymin, anchor);
                while lo < hi {
                    let mid = lo + (hi - lo) / 2;
                    if sdf_at(mid) > 0.0 { hi = mid } else { lo = mid + 1 }
                }
                let ylo = lo;
                scratch.act.push((i as u32, ylo, yhi));
                if ylo < u_lo { u_lo = ylo; }
                if yhi > u_hi { u_hi = yhi; }
            }
            if scratch.act.is_empty() {
                continue;
            }

            for &(ii, _, _) in scratch.act.iter() {
                scratch.ntab[ii as usize] = usize::MAX;
            }

            for y in u_lo..=u_hi {
                let wy = y as f32;

                let mut ncov = 0u32;
                let mut cov_i = 0usize;
                let mut cov_yhi = 0i32;
                for &(ii, ylo, yhi) in scratch.act.iter() {
                    if y >= ylo && y <= yhi {
                        ncov += 1;
                        cov_i = ii as usize;
                        cov_yhi = yhi;
                    }
                }
                if ncov == 0 {
                    continue;
                }

                let final_island;
                let final_yhi;
                if ncov == 1 {
                    // only one island has sdf > 0 here; the others can never be best/second-with->0
                    final_island = cov_i;
                    final_yhi = cov_yhi;
                } else {
                    let mut best_sdf = f32::NEG_INFINITY;
                    let mut best_island: i32 = -1;
                    let mut second_sdf = f32::NEG_INFINITY;
                    let mut second_island: i32 = -1;
                    let mut best_yhi = 0i32;
                    let mut second_yhi = 0i32;

                    for &(ii, ylo, yhi) in scratch.act.iter() {
                        if y < ylo || y > yhi {
                            continue;
                        }
                        let i = ii as usize;
                        let isl = islands[i];
                        let r_eff = scratch.col[i * 3];
                        let px = scratch.col[i * 3 + 1];
                        let pz = scratch.col[i * 3 + 2];
                        let mut py = wy - isl.center[1];
                        py /= isl.scale[1];
                        let dist = mag(px, py, pz);
                        // detail = GetNoise() == 0 (no noise layers)
                        let sdf = r_eff - dist + 0.0;

                        if sdf > best_sdf {
                            second_sdf = best_sdf;
                            second_island = best_island;
                            second_yhi = best_yhi;
                            best_sdf = sdf;
                            best_island = i as i32;
                            best_yhi = yhi;
                        } else if sdf > second_sdf {
                            second_sdf = sdf;
                            second_island = i as i32;
                            second_yhi = yhi;
                        }
                    }

                    if best_island < 0 || best_sdf <= 0.0 {
                        continue;
                    }

                    let mut fi = best_island as usize;
                    let mut fy = best_yhi;

                    if second_island >= 0 && second_sdf > 0.0 {
                        let mixability_host = islands[best_island as usize].mixability;
                        if mixability_host > 0.0 {
                            let mut overlap01 = second_sdf / (best_sdf + 1e-4);
                            if overlap01 > 1.0 { overlap01 = 1.0 } else if overlap01 < 0.0 { overlap01 = 0.0 }
                            if overlap01 > 0.0 {
                                let nn = mix_noise01(wx, y, wz, world_seed);
                                let p = mixability_host * overlap01;
                                if nn < p {
                                    fi = second_island as usize;
                                    fy = second_yhi;
                                }
                            }
                        }
                    }
                    final_island = fi;
                    final_yhi = fy;
                }

                let fin = islands[final_island];
                // sdf_here > 0 is guaranteed; sdf_above > 0 for y < yhi (monotone, contiguous), exact eval at y == yhi
                let is_surface = if y < final_yhi {
                    false
                } else {
                    let r_eff = scratch.col[final_island * 3];
                    let px = scratch.col[final_island * 3 + 1];
                    let pz = scratch.col[final_island * 3 + 2];
                    let mut py = (wy + 1.0) - fin.center[1];
                    py /= fin.scale[1];
                    let sdf_above = r_eff - mag(px, py, pz) + 0.0;
                    sdf_above <= 0.0
                };

                let vb_off = scratch.vb_off[final_island];
                if scratch.ntab[final_island] == usize::MAX {
                    let mut cnt = 0usize;
                    for b in fin.vbands.iter() {
                        let n01 = 0.5 * (open_simplex2_2d(b.seed, b.freq, fwx, fwz) + 1.0);
                        if n01 < b.mask_threshold { continue; }
                        scratch.tab[vb_off + cnt] = TB {
                            shift: (n01 - 0.5) * 2.0 * b.warp01,
                            core_min: b.core_min, core_max: b.core_max,
                            fade_min: b.fade_min, fade_max: b.fade_max,
                            priority: b.priority, cap_rule: b.cap_rule, block: b.block,
                        };
                        cnt += 1;
                    }
                    scratch.ntab[final_island] = cnt;
                }
                let cnt = scratch.ntab[final_island];
                let h = scratch.hy[final_island * HEIGHT + y as usize];
                let type_byte = block_by_vbands(fin, &scratch.tab[vb_off..vb_off + cnt], h, is_surface);
                types[index_of(x, y as usize, z)] = type_byte;
                if crate::blocks::is_solid(type_byte) {
                    any_solid = true;
                }
            }
        }
    }
    let _ = lerp;
    any_solid
}
