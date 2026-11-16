//! IslandRecipe.BuildAsset + IslandData constructor: island parameters for the vertical-band islands the game makes.
use crate::biomes::*;
use crate::dotnet_random::DotNetRandom;

#[derive(Clone, Debug)]
pub struct VBand {
    pub block: u8,
    pub core_min: f32,
    pub core_max: f32,
    pub fade_min: f32,
    pub fade_max: f32,
    pub priority: i32,
    pub cap_rule: i32,
    pub warp01: f32,
    pub mask_threshold: f32,
    pub seed: i32,
    pub freq: f32,
}

#[derive(Clone, Debug)]
pub struct Island {
    pub center: [f32; 3],
    pub radius: f32,
    pub scale: [f32; 3],
    pub blend_zone: f32,
    pub mixability: f32,
    pub size01: f32,
    pub is_planet: bool,
    pub biome: i32,
    pub island_seed: i32,
    pub has_shape: bool,
    pub shape_seed: i32,
    pub shape_freq: f32,
    pub shape_warp: f32,
    pub max_radius: f32,
    pub vbands: Vec<VBand>,
}

#[inline]
pub fn clamp01(v: f32) -> f32 {
    if v < 0.0 { 0.0 } else if v > 1.0 { 1.0 } else { v }
}

#[inline]
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * clamp01(t)
}

#[inline]
fn fmax(a: f32, b: f32) -> f32 {
    if a > b { a } else { b }
}

pub fn stable_hash(v: &[i32]) -> i32 {
    let mut h: u32 = 2166136261;
    for &x in v {
        h ^= x as u32;
        h = h.wrapping_mul(16777619);
    }
    (h & 0x7FFFFFFF) as i32
}

fn sample_f(r: &mut DotNetRandom, range: FloatRange) -> f32 {
    lerp(range.min as f32, range.max as f32, r.next_double() as f32)
}

fn sample_i(r: &mut DotNetRandom, range: IntRange) -> i32 {
    r.next_range(range.min, range.max + 1)
}

/// BiomeDB.CreateIsland (register = false).
pub fn create_island(db: &BiomeDatabase, biome: i32, world_seed: i32, center_x: f32, center_z: f32, salt: i32, size01: f32) -> Island {
    let island_seed = stable_hash(&[world_seed, salt, center_x.floor() as i32, center_z.floor() as i32]);
    let mut rng = DotNetRandom::new(island_seed);

    let entry = db.entry(biome).expect("biome recipe");
    let recipe = &entry.recipe;

    // ---- IslandRecipe.BuildAsset(centerXZ, islandSeed, rng, size01) ----
    let k = {
        let v = size01;
        if v < 0.01 { 0.01 } else if v > 1.0 { 1.0 } else { v }
    };
    let base_radius = sample_f(&mut rng, recipe.radius);
    let r = base_radius * k;
    const REFERENCE_RADIUS: f32 = 50.0;

    let center = [center_x, r * 0.5, center_z];
    let sx = lerp(recipe.radius_scale.min.x as f32, recipe.radius_scale.max.x as f32, rng.next_double() as f32);
    let sy = lerp(recipe.radius_scale.min.y as f32, recipe.radius_scale.max.y as f32, rng.next_double() as f32);
    let sz = lerp(recipe.radius_scale.min.z as f32, recipe.radius_scale.max.z as f32, rng.next_double() as f32);
    let blend_zone = sample_f(&mut rng, recipe.blend_zone);

    // shape noise
    let (shape_seed_asset, shape_freq_asset, shape_warp);
    {
        let mut rng2 = DotNetRandom::new(stable_hash(&[island_seed, recipe.shape_noise.seed_offset]));
        let base_freq = sample_f(&mut rng2, recipe.shape_noise.frequency);
        let scaled_freq = base_freq * (REFERENCE_RADIUS / fmax(1e-4, r));
        shape_seed_asset = island_seed.wrapping_add(recipe.shape_noise.seed_offset);
        shape_freq_asset = scaled_freq;
        let _octaves = sample_i(&mut rng2, recipe.shape_noise.octaves);
        shape_warp = sample_f(&mut rng2, recipe.shape_warp);
        let _threshold = sample_f(&mut rng2, recipe.shape_threshold);
    }

    let mut vbands = Vec::new();
    for (i, l) in recipe.v_bands.iter().enumerate() {
        let mut rng_b = DotNetRandom::new(stable_hash(&[island_seed, i as i32, l.noise.seed_offset]));

        // L.core.Normalize(); L.fade.Normalize();
        let (mut cmin, mut cmax) = (l.core.min01 as f32, l.core.max01 as f32);
        if cmin > cmax {
            std::mem::swap(&mut cmin, &mut cmax);
        }
        cmin = clamp01(cmin);
        cmax = clamp01(cmax);
        let (mut fmin, mut fmax) = (l.fade.min01 as f32, l.fade.max01 as f32);
        if fmin > fmax {
            std::mem::swap(&mut fmin, &mut fmax);
        }
        fmin = clamp01(fmin);
        fmax = clamp01(fmax);

        let warp01 = clamp01(sample_f(&mut rng_b, l.warp));
        let thr = clamp01(sample_f(&mut rng_b, l.threshold));
        let base_freq = sample_f(&mut rng_b, l.noise.frequency);
        let scaled_freq = base_freq * (REFERENCE_RADIUS / fmax_(1e-4, r));
        let _octaves = sample_i(&mut rng_b, l.noise.octaves);

        // ---- IslandData ctor: CompiledVBand ----
        let seed_asset = island_seed.wrapping_add(l.noise.seed_offset);
        vbands.push(VBand {
            block: l.block as u8,
            core_min: clamp01(cmin.min(cmax)),
            core_max: clamp01(cmin.max(cmax)),
            fade_min: clamp01(fmin.min(fmax)),
            fade_max: clamp01(fmin.max(fmax)),
            priority: l.priority,
            cap_rule: l.cap_rule,
            warp01: clamp01(warp01),
            mask_threshold: clamp01(thr),
            seed: seed_asset ^ island_seed,
            freq: scaled_freq,
        });
    }

    // ---- IslandData ctor ----
    let size01c = clamp01(size01);
    let (has_shape, shape_seed, shape_freq, shape_warp_f) = if shape_freq_asset > 0.0 {
        (true, shape_seed_asset ^ island_seed, shape_freq_asset, shape_warp)
    } else {
        (false, 0, 0.0, 0.0)
    };
    let max_radius = r * (1.0 + shape_warp_f.abs());

    Island {
        center,
        radius: r,
        scale: [sx, sy, sz],
        blend_zone,
        mixability: clamp01(entry.mixability as f32),
        size01: size01c,
        is_planet: size01c >= (254.0 / 255.0),
        biome,
        island_seed,
        has_shape,
        shape_seed,
        shape_freq,
        shape_warp: shape_warp_f,
        max_radius,
        vbands,
    }
}

#[inline]
fn fmax_(a: f32, b: f32) -> f32 {
    if a > b { a } else { b }
}

impl Island {
    /// IslandData.ContainsChunk
    pub fn contains_chunk(&self, cx: i32, cz: i32) -> bool {
        let x_min = (cx * 16) as f32;
        let x_max = x_min + 16.0;
        let z_min = (cz * 16) as f32;
        let z_max = z_min + 16.0;

        let nx = if self.center[0] < x_min { x_min } else if self.center[0] > x_max { x_max } else { self.center[0] };
        let nz = if self.center[2] < z_min { z_min } else if self.center[2] > z_max { z_max } else { self.center[2] };

        let dx = (nx - self.center[0]) / (self.max_radius * self.scale[0]);
        let dz = (nz - self.center[2]) / (self.max_radius * self.scale[2]);

        let dist2 = dx * dx + dz * dz;
        dist2 <= 1.0
    }
}
