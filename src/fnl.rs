//! FastNoiseLite subset used by the game: OpenSimplex2 (2D) and Cellular (2D, Distance).
use crate::tables::{GRADIENTS_2D, RAND_VECS_2D};

const PRIME_X: i32 = 501125321;
const PRIME_Y: i32 = 1136930381;

#[inline(always)]
fn fast_floor(f: f32) -> i32 {
    if f >= 0.0 { f as i32 } else { (f as i32).wrapping_sub(1) }
}

#[inline(always)]
fn fast_round(f: f32) -> i32 {
    if f >= 0.0 { (f + 0.5) as i32 } else { (f - 0.5) as i32 }
}

#[inline(always)]
fn hash2(seed: i32, x_primed: i32, y_primed: i32) -> i32 {
    (seed ^ x_primed ^ y_primed).wrapping_mul(0x27d4eb2d)
}

#[inline(always)]
fn grad_coord_2d(seed: i32, x_primed: i32, y_primed: i32, xd: f32, yd: f32) -> f32 {
    let mut hash = hash2(seed, x_primed, y_primed);
    hash ^= hash >> 15;
    hash &= 127 << 1;
    let xg = GRADIENTS_2D[hash as usize];
    let yg = GRADIENTS_2D[(hash | 1) as usize];
    xd * xg + yd * yg
}

const SQRT3: f32 = 1.7320508075688772935274463415059;
const G2: f32 = (3.0 - SQRT3) / 6.0;
const F2: f32 = 0.5 * (SQRT3 - 1.0);

fn single_simplex_2d(seed: i32, x: f32, y: f32) -> f32 {
    let mut i = fast_floor(x);
    let mut j = fast_floor(y);
    let xi = x - i as f32;
    let yi = y - j as f32;

    let t = (xi + yi) * G2;
    let x0 = xi - t;
    let y0 = yi - t;

    i = i.wrapping_mul(PRIME_X);
    j = j.wrapping_mul(PRIME_Y);

    let n0;
    let n1;
    let n2;

    let a = 0.5 - x0 * x0 - y0 * y0;
    if a <= 0.0 {
        n0 = 0.0;
    } else {
        n0 = (a * a) * (a * a) * grad_coord_2d(seed, i, j, x0, y0);
    }

    let c = (2.0 * (1.0 - 2.0 * G2) * (1.0 / G2 - 2.0)) * t + ((-2.0 * (1.0 - 2.0 * G2) * (1.0 - 2.0 * G2)) + a);
    if c <= 0.0 {
        n2 = 0.0;
    } else {
        let x2 = x0 + (2.0 * G2 - 1.0);
        let y2 = y0 + (2.0 * G2 - 1.0);
        n2 = (c * c) * (c * c) * grad_coord_2d(seed, i.wrapping_add(PRIME_X), j.wrapping_add(PRIME_Y), x2, y2);
    }

    if y0 > x0 {
        let x1 = x0 + G2;
        let y1 = y0 + (G2 - 1.0);
        let b = 0.5 - x1 * x1 - y1 * y1;
        if b <= 0.0 {
            n1 = 0.0;
        } else {
            n1 = (b * b) * (b * b) * grad_coord_2d(seed, i, j.wrapping_add(PRIME_Y), x1, y1);
        }
    } else {
        let x1 = x0 + (G2 - 1.0);
        let y1 = y0 + G2;
        let b = 0.5 - x1 * x1 - y1 * y1;
        if b <= 0.0 {
            n1 = 0.0;
        } else {
            n1 = (b * b) * (b * b) * grad_coord_2d(seed, i.wrapping_add(PRIME_X), j, x1, y1);
        }
    }

    (n0 + n1 + n2) * 99.83685446303647
}

/// FastNoiseLite.GetNoise(x, y) with NoiseType.OpenSimplex2, fractal None.
#[inline]
pub fn open_simplex2_2d(seed: i32, freq: f32, mut x: f32, mut y: f32) -> f32 {
    x *= freq;
    y *= freq;
    let t = (x + y) * F2;
    x += t;
    y += t;
    single_simplex_2d(seed, x, y)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CellularDistance {
    Euclidean = 0,
    EuclideanSq = 1,
    Manhattan = 2,
    Hybrid = 3,
}

impl CellularDistance {
    pub fn from_i32(v: i32) -> Self {
        match v {
            1 => Self::EuclideanSq,
            2 => Self::Manhattan,
            3 => Self::Hybrid,
            _ => Self::Euclidean,
        }
    }
}

/// FastNoiseLite.GetNoise(x, y) with NoiseType.Cellular, CellularReturnType.Distance.
pub fn cellular_distance_2d(seed: i32, freq: f32, jitter_modifier: f32, dist_fn: CellularDistance, mut x: f32, mut y: f32) -> f32 {
    x *= freq;
    y *= freq;

    let xr = fast_round(x);
    let yr = fast_round(y);

    let mut distance0 = f32::MAX;
    let mut distance1 = f32::MAX;

    let cellular_jitter = 0.43701595_f32 * jitter_modifier;

    let mut x_primed = (xr - 1).wrapping_mul(PRIME_X);
    let y_primed_base = (yr - 1).wrapping_mul(PRIME_Y);

    for xi in (xr - 1)..=(xr + 1) {
        let mut y_primed = y_primed_base;
        for yi in (yr - 1)..=(yr + 1) {
            let hash = hash2(seed, x_primed, y_primed);
            let idx = (hash & (255 << 1)) as usize;

            let vec_x = (xi as f32 - x) + RAND_VECS_2D[idx] * cellular_jitter;
            let vec_y = (yi as f32 - y) + RAND_VECS_2D[idx | 1] * cellular_jitter;

            let new_distance = match dist_fn {
                CellularDistance::Euclidean | CellularDistance::EuclideanSq => vec_x * vec_x + vec_y * vec_y,
                CellularDistance::Manhattan => vec_x.abs() + vec_y.abs(),
                CellularDistance::Hybrid => (vec_x.abs() + vec_y.abs()) + (vec_x * vec_x + vec_y * vec_y),
            };

            // FastMax(FastMin(distance1, newDistance), distance0)
            let m = if distance1 < new_distance { distance1 } else { new_distance };
            distance1 = if m > distance0 { m } else { distance0 };
            if new_distance < distance0 {
                distance0 = new_distance;
            }
            y_primed = y_primed.wrapping_add(PRIME_Y);
        }
        x_primed = x_primed.wrapping_add(PRIME_X);
    }

    if dist_fn == CellularDistance::Euclidean {
        distance0 = (distance0 as f64).sqrt() as f32;
    }

    distance0 - 1.0
}
