//! FastNoiseLite subset used by the game: OpenSimplex2 (2D) and Cellular (2D, Distance).
use crate::tables::{GRADIENTS_2D, RAND_VECS_2D};

const PRIME_X: i32 = 501125321;
const PRIME_Y: i32 = 1136930381;
const PRIME_Z: i32 = 1720413743;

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

// ---------------------------------------------------------------------------------------------
// 3D OpenSimplex2 with default 3D transform and FBm fractal (ports FastNoiseLite.cs as used by
// ClaudeFlora / EcsTreeWorldBridge: NoiseType.OpenSimplex2, FractalType.FBm, lacunarity 2, gain 0.5).
// ---------------------------------------------------------------------------------------------

use crate::tables::GRADIENTS_3D;

#[inline(always)]
fn hash3(seed: i32, x_primed: i32, y_primed: i32, z_primed: i32) -> i32 {
    (seed ^ x_primed ^ y_primed ^ z_primed).wrapping_mul(0x27d4eb2d)
}

#[inline(always)]
fn grad_coord_3d(seed: i32, x_primed: i32, y_primed: i32, z_primed: i32, xd: f32, yd: f32, zd: f32) -> f32 {
    let mut hash = hash3(seed, x_primed, y_primed, z_primed);
    hash ^= hash >> 15;
    hash &= 63 << 2;
    let xg = GRADIENTS_3D[hash as usize];
    let yg = GRADIENTS_3D[(hash | 1) as usize];
    let zg = GRADIENTS_3D[(hash | 2) as usize];
    xd * xg + yd * yg + zd * zg
}

/// `SingleOpenSimplex2(seed, x, y, z)` (non-S variant, two offset rotated cube grids).
fn single_open_simplex2_3d(mut seed: i32, x: f32, y: f32, z: f32) -> f32 {
    let mut i = fast_round(x);
    let mut j = fast_round(y);
    let mut k = fast_round(z);
    let mut x0 = x - i as f32;
    let mut y0 = y - j as f32;
    let mut z0 = z - k as f32;
    let mut x_n = ((-1.0f32 - x0) as i32) | 1;
    let mut y_n = ((-1.0f32 - y0) as i32) | 1;
    let mut z_n = ((-1.0f32 - z0) as i32) | 1;
    let mut ax0 = x_n as f32 * -x0;
    let mut ay0 = y_n as f32 * -y0;
    let mut az0 = z_n as f32 * -z0;
    i = i.wrapping_mul(PRIME_X);
    j = j.wrapping_mul(PRIME_Y);
    k = k.wrapping_mul(PRIME_Z);
    let mut value = 0f32;
    let mut a = (0.6f32 - x0 * x0) - (y0 * y0 + z0 * z0);
    let mut l = 0;
    loop {
        if a > 0.0 {
            value += (a * a) * (a * a) * grad_coord_3d(seed, i, j, k, x0, y0, z0);
        }
        if ax0 >= ay0 && ax0 >= az0 {
            let mut b = a + ax0 + ax0;
            if b > 1.0 {
                b -= 1.0;
                value += (b * b) * (b * b)
                    * grad_coord_3d(seed, i.wrapping_sub(x_n.wrapping_mul(PRIME_X)), j, k, x0 + x_n as f32, y0, z0);
            }
        } else if ay0 > ax0 && ay0 >= az0 {
            let mut b = a + ay0 + ay0;
            if b > 1.0 {
                b -= 1.0;
                value += (b * b) * (b * b)
                    * grad_coord_3d(seed, i, j.wrapping_sub(y_n.wrapping_mul(PRIME_Y)), k, x0, y0 + y_n as f32, z0);
            }
        } else {
            let mut b = a + az0 + az0;
            if b > 1.0 {
                b -= 1.0;
                value += (b * b) * (b * b)
                    * grad_coord_3d(seed, i, j, k.wrapping_sub(z_n.wrapping_mul(PRIME_Z)), x0, y0, z0 + z_n as f32);
            }
        }
        if l == 1 {
            break;
        }
        l += 1;
        ax0 = 0.5 - ax0;
        ay0 = 0.5 - ay0;
        az0 = 0.5 - az0;
        x0 = x_n as f32 * ax0;
        y0 = y_n as f32 * ay0;
        z0 = z_n as f32 * az0;
        a += (0.75 - ax0) - (ay0 + az0);
        i = i.wrapping_add((x_n >> 1) & PRIME_X);
        j = j.wrapping_add((y_n >> 1) & PRIME_Y);
        k = k.wrapping_add((z_n >> 1) & PRIME_Z);
        x_n = -x_n;
        y_n = -y_n;
        z_n = -z_n;
        seed = !seed;
    }
    value * 32.69428253173828125_f32
}

/// `FastNoiseLite.CalculateFractalBounding` for gain 0.5 and `octaves`.
pub fn fbm_bounding(octaves: i32, gain: f32) -> f32 {
    let g = gain.abs();
    let mut amp = g;
    let mut amp_fractal = 1.0f32;
    for _ in 1..octaves {
        amp_fractal += amp;
        amp *= g;
    }
    1.0 / amp_fractal
}

/// `FastNoiseLite.GetNoise(x, y, z)` with NoiseType.OpenSimplex2, FractalType.FBm (lacunarity 2,
/// gain 0.5, weighted strength 0), default 3D transform, given frequency, octaves and seed.
pub fn open_simplex2_fbm_3d(seed: i32, freq: f32, octaves: i32, mut x: f32, mut y: f32, mut z: f32) -> f32 {
    // TransformNoiseCoordinate: frequency, then DefaultOpenSimplex2 rotation
    x *= freq;
    y *= freq;
    z *= freq;
    const R3: f32 = 2.0 / 3.0;
    let r = (x + y + z) * R3;
    x = r - x;
    y = r - y;
    z = r - z;

    let mut s = seed;
    let mut sum = 0f32;
    let mut amp = fbm_bounding(octaves, 0.5);
    for _ in 0..octaves {
        let noise = single_open_simplex2_3d(s, x, y, z);
        s = s.wrapping_add(1); // seed++ in GenFractalFBm
        sum += noise * amp;
        // weighted strength is 0, so the Lerp(1, ., 0) factor is exactly 1
        x *= 2.0;
        y *= 2.0;
        z *= 2.0;
        amp *= 0.5;
    }
    sum
}
/// `FastNoiseLite.GetNoise(x, y, z)` with NoiseType.OpenSimplex2 and FractalType.None (the game's
/// flora noise: `CreateNoiseForProto` never sets a fractal type). Default 3D transform applied.
pub fn open_simplex2_3d(seed: i32, freq: f32, mut x: f32, mut y: f32, mut z: f32) -> f32 {
    x *= freq;
    y *= freq;
    z *= freq;
    const R3: f32 = 2.0 / 3.0;
    let r = (x + y + z) * R3;
    x = r - x;
    y = r - y;
    z = r - z;
    single_open_simplex2_3d(seed, x, y, z)
}