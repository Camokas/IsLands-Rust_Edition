//! Sky facade: combines [`crate::daynight`] and [`crate::weather`] into the final values a
//! renderer needs (sun/moon direction + colour + intensity, ambient, fog, sky colour).
//!
//! Coordinate convention (Unity): left-handed, +Y up, +Z forward, +X right; Euler order ZXY.
//! The sun moves in the YZ plane: it rises on the -Z horizon at `time01 = 0.25`, is straight
//! overhead at 0.5 and sets on the +Z horizon at 0.75 (`sun_dir = (0, sin e, -cos e)`, `e = 360*t - 90`).
//! The sun light *travels* along its transform forward `sun_forward`; the unit vector pointing
//! FROM the ground TO the sun is `sun_dir = -sun_forward` (this is `_WorldSpaceLightPos0` in shaders).
//! `time01`: fraction of the day (0 = 00:00). Intensities are Unity light intensity units
//! (URP, linear). Colours are linear RGB 0..1 unless noted.
//!
//! What is faithful and what is derived:
//! * Light directions/intensities, ambient/reflection intensity, shadow mode: exact port of
//!   `UpdateLights()`.
//! * Light colours: `m_Color` white times colour temperature (sun 6600 K, moon 15000 K);
//!   the Kelvin->RGB function is an approximation of Unity's native one.
//! * Fog: exact serialized presets/transition (see weather.rs, including the scene's preset
//!   mislabel quirk).
//! * Sky colour: the scene's skybox is Unity's built-in `Skybox/Procedural` (material
//!   `CustomSkybox.mat`: SunSize 0.035, Convergence 3, Atmosphere 1.56, Exposure 1.35,
//!   SkyTint 0.5 grey, Ground 0.896 grey, SunDisk=HighQuality, linear colour space). The
//!   shader is reimplemented on the CPU from its known source ([`SkyboxParams::sample`]).
//! * Ambient colour: the scene uses `AmbientMode.Skybox`, i.e. spherical harmonics baked from the
//!   skybox at runtime. Here it is approximated by the procedural sky sampled at zenith
//!   (`ambient_sky`), horizon (`ambient_equator`) and nadir (`ambient_ground`) multiplied by
//!   `ambientIntensity` (an approximation, not Unity's exact SH projection).
//! * Weather does not alter light or ambient in the original game, only fog and the shader
//!   globals `_WeatherProgress` / `_WeatherType`, which are passed through.

use crate::daynight::{
    clamp01, color_temperature_to_rgb, ClockRole, DayNightCycle, DayNightConfig, LightState, Quat, SunShadows, MOON_COLOR_TEMPERATURE_K,
    SUN_COLOR_TEMPERATURE_K, SUN_SHADOW_BIAS, SUN_SHADOW_NEAR_PLANE, SUN_SHADOW_NORMAL_BIAS, SUN_SHADOW_STRENGTH,
};
use crate::weather::{
    fog_variant_for, FogController, FogRender, FogVariant, NetRole, NetView, PrecipitationKind, PrefabId, WeatherController, WeatherEvent,
};

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn len(a: [f32; 3]) -> f32 {
    dot(a, a).sqrt()
}
fn norm(a: [f32; 3]) -> [f32; 3] {
    let l = len(a);
    [a[0] / l, a[1] / l, a[2] / l]
}
fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// Parameters of the `Skybox/Procedural` material (serialized values of `CustomSkybox.mat`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SkyboxParams {
    pub sun_size: f32,
    pub sun_size_convergence: f32,
    pub atmosphere_thickness: f32,
    pub exposure: f32,
    /// `_SkyTint` as serialized (gamma values; the shader converts linear->gamma again, so these are used directly).
    pub sky_tint_gamma: [f32; 3],
    /// `_GroundColor` as serialized (gamma); converted to linear here (the project is in linear colour space).
    pub ground_color_gamma: [f32; 3],
}

impl SkyboxParams {
    pub fn scene_default() -> Self {
        SkyboxParams {
            sun_size: 0.035,
            sun_size_convergence: 3.0,
            atmosphere_thickness: 1.56,
            exposure: 1.35,
            sky_tint_gamma: [0.5, 0.5, 0.5],
            ground_color_gamma: [0.8962264, 0.8962264, 0.8962264],
        }
    }

    /// Colour (linear RGB, HDR) of the sky in world direction `view_dir`, for a sun at
    /// `sun_dir` (unit vector towards the sun) with light colour `light_color` (= colour *
    /// intensity, linear). Port of the vertex+fragment stages of Unity's `Skybox-Procedural.shader`
    /// (2 scattering samples, high-quality sun disk).
    pub fn sample(&self, view_dir: [f32; 3], sun_dir: [f32; 3], light_color: [f32; 3]) -> [f32; 3] {
        const K_INNER_RADIUS: f32 = 1.0;
        const K_INNER_RADIUS2: f32 = 1.0;
        const K_OUTER_RADIUS: f32 = 1.025;
        const K_OUTER_RADIUS2: f32 = 1.050625;
        const K_CAMERA_HEIGHT: f32 = 0.0001;
        const K_MIE: f32 = 0.0010;
        const K_SUN_BRIGHTNESS: f32 = 20.0;
        const K_MAX_SCATTER: f32 = 50.0;
        const K_KM_ESUN: f32 = K_MIE * K_SUN_BRIGHTNESS;
        const K_KM4PI: f32 = K_MIE * 4.0 * 3.14159265;
        const K_SCALE: f32 = 1.0 / (K_OUTER_RADIUS - 1.0);
        const K_SCALE_DEPTH: f32 = 0.25;
        const K_SCALE_OVER_SCALE_DEPTH: f32 = (1.0 / (K_OUTER_RADIUS - 1.0)) / 0.25;
        const MIE_G: f32 = -0.990;
        const MIE_G2: f32 = 0.9801;
        const SKY_GROUND_THRESHOLD: f32 = 0.02;
        const HD_SUNDISK_FACTOR: f32 = 15.0;

        fn scale(in_cos: f32) -> f32 {
            let x = 1.0 - in_cos;
            0.25 * (-0.00287 + x * (0.459 + x * (3.83 + x * (-6.80 + x * 5.25)))).exp()
        }

        let eye_ray = norm(view_dir);
        let tint = self.sky_tint_gamma;
        let def = [0.65f32, 0.57, 0.475];
        let rng = 0.15f32;
        let mut inv_wl = [0.0f32; 3];
        for i in 0..3 {
            let wl = (def[i] - rng) + ((def[i] + rng) - (def[i] - rng)) * (1.0 - tint[i]);
            inv_wl[i] = 1.0 / wl.powi(4);
        }
        let rayleigh = 0.0025 * self.atmosphere_thickness.powf(2.5); // lerp(0, 0.0025, pow(t, 2.5)) (unclamped)
        let k_kr_esun = rayleigh * K_SUN_BRIGHTNESS;
        let k_kr4pi = rayleigh * 4.0 * 3.14159265;

        let camera_pos = [0.0, K_INNER_RADIUS + K_CAMERA_HEIGHT, 0.0];
        let mut c_in = [0.0f32; 3];
        let mut c_out = [0.0f32; 3];

        if eye_ray[1] >= 0.0 {
            // Sky
            let far = (K_OUTER_RADIUS2 + K_INNER_RADIUS2 * eye_ray[1] * eye_ray[1] - K_INNER_RADIUS2).sqrt() - K_INNER_RADIUS * eye_ray[1];
            let height = K_INNER_RADIUS + K_CAMERA_HEIGHT;
            let depth = (K_SCALE_OVER_SCALE_DEPTH * (-K_CAMERA_HEIGHT)).exp();
            let start_angle = dot(eye_ray, camera_pos) / height;
            let start_offset = depth * scale(start_angle);
            let sample_length = far / 2.0;
            let scaled_length = sample_length * K_SCALE;
            let sample_ray = [eye_ray[0] * sample_length, eye_ray[1] * sample_length, eye_ray[2] * sample_length];
            let mut sample_point = [
                camera_pos[0] + sample_ray[0] * 0.5,
                camera_pos[1] + sample_ray[1] * 0.5,
                camera_pos[2] + sample_ray[2] * 0.5,
            ];
            let mut front = [0.0f32; 3];
            for _ in 0..2 {
                let h = len(sample_point);
                let d = (K_SCALE_OVER_SCALE_DEPTH * (K_INNER_RADIUS - h)).exp();
                let light_angle = dot(sun_dir, sample_point) / h;
                let camera_angle = dot(eye_ray, sample_point) / h;
                let scatter = start_offset + d * (scale(light_angle) - scale(camera_angle));
                let s = scatter.clamp(0.0, K_MAX_SCATTER);
                for c in 0..3 {
                    let attenuate = (-s * (inv_wl[c] * k_kr4pi + K_KM4PI)).exp();
                    front[c] += attenuate * (d * scaled_length);
                }
                for c in 0..3 {
                    sample_point[c] += sample_ray[c];
                }
            }
            for c in 0..3 {
                c_in[c] = front[c] * (inv_wl[c] * k_kr_esun);
                c_out[c] = front[c] * K_KM_ESUN;
            }
        } else {
            // Ground
            let far = (-K_CAMERA_HEIGHT) / f32::min(-0.001, eye_ray[1]);
            let pos = [camera_pos[0] + far * eye_ray[0], camera_pos[1] + far * eye_ray[1], camera_pos[2] + far * eye_ray[2]];
            let depth = (-K_CAMERA_HEIGHT * (1.0 / K_SCALE_DEPTH)).exp();
            let camera_angle = dot([-eye_ray[0], -eye_ray[1], -eye_ray[2]], pos);
            let light_angle = dot(sun_dir, pos);
            let camera_scale = scale(camera_angle);
            let light_scale = scale(light_angle);
            let camera_offset = depth * camera_scale;
            let temp = light_scale + camera_scale;
            let sample_length = far / 2.0;
            let scaled_length = sample_length * K_SCALE;
            let sample_ray = [eye_ray[0] * sample_length, eye_ray[1] * sample_length, eye_ray[2] * sample_length];
            let mut sample_point = [
                camera_pos[0] + sample_ray[0] * 0.5,
                camera_pos[1] + sample_ray[1] * 0.5,
                camera_pos[2] + sample_ray[2] * 0.5,
            ];
            let mut front = [0.0f32; 3];
            let mut attenuate = [0.0f32; 3];
            for _ in 0..2 {
                let h = len(sample_point);
                let d = (K_SCALE_OVER_SCALE_DEPTH * (K_INNER_RADIUS - h)).exp();
                let scatter = d * temp - camera_offset;
                let s = scatter.clamp(0.0, K_MAX_SCATTER);
                for c in 0..3 {
                    attenuate[c] = (-s * (inv_wl[c] * k_kr4pi + K_KM4PI)).exp();
                    front[c] += attenuate[c] * (d * scaled_length);
                }
                for c in 0..3 {
                    sample_point[c] += sample_ray[c];
                }
            }
            for c in 0..3 {
                c_in[c] = front[c] * (inv_wl[c] * k_kr_esun + K_KM_ESUN);
                c_out[c] = attenuate[c].clamp(0.0, 1.0);
            }
        }

        let ground_lin = [
            srgb_to_linear(self.ground_color_gamma[0]),
            srgb_to_linear(self.ground_color_gamma[1]),
            srgb_to_linear(self.ground_color_gamma[2]),
        ];
        let cos_l = dot(sun_dir, eye_ray);
        let rayleigh_phase = 0.75 + 0.75 * cos_l * cos_l;
        let light_color_intensity = len(light_color).clamp(0.25, 1.0);

        let sky_ground_factor = -eye_ray[1] / SKY_GROUND_THRESHOLD;
        let f = clamp01(sky_ground_factor);
        let mut col = [0.0f32; 3];
        for c in 0..3 {
            let ground = self.exposure * (c_in[c] + ground_lin[c] * c_out[c]);
            let sky = self.exposure * (c_in[c] * rayleigh_phase);
            col[c] = sky + (ground - sky) * f;
        }
        if sky_ground_factor < 0.0 {
            // high-quality sun disk
            let focused = clamp01(dot(sun_dir, eye_ray)).powf(self.sun_size_convergence);
            let e = -focused;
            let e2 = focused * focused;
            let mut temp = 1.0 + MIE_G2 - 2.0 * MIE_G * e;
            temp = temp.powf(self.sun_size.powf(0.65) * 10.0);
            temp = f32::max(temp, 1.0e-4);
            let mie = 1.5 * ((1.0 - MIE_G2) / (2.0 + MIE_G2)) * (1.0 + e2) / temp;
            for c in 0..3 {
                let sun_color = HD_SUNDISK_FACTOR * clamp01(c_out[c]) * light_color[c] / light_color_intensity;
                col[c] += sun_color * mie;
            }
        }
        col
    }
}

/// Final per-frame sky/lighting values.
#[derive(Clone, Debug)]
pub struct SkyFrame {
    /// Input time (0..1).
    pub time01: f32,
    /// Real-world style clock, hours 0..24.
    pub hour: f32,

    /// Unit vector from the ground TOWARDS the sun (Unity world space).
    pub sun_dir: [f32; 3],
    /// Direction the sun light travels (= sun transform forward = `-sun_dir`).
    pub sun_forward: [f32; 3],
    /// Sun transform world rotation (`Quaternion.Euler(angle-90, 0, 0)`).
    pub sun_rotation: Quat,
    /// Linear RGB colour of the sun light (colour temperature 6600 K), without intensity.
    pub sun_color: [f32; 3],
    /// Unity light intensity (0 below the horizon).
    pub sun_intensity: f32,
    pub sun_shadows: SunShadows,
    pub sun_shadow_strength: f32,
    pub sun_shadow_bias: f32,
    pub sun_shadow_normal_bias: f32,
    pub sun_shadow_near_plane: f32,

    pub moon_dir: [f32; 3],
    pub moon_forward: [f32; 3],
    pub moon_rotation: Quat,
    /// Linear RGB of the moon light (15000 K).
    pub moon_color: [f32; 3],
    pub moon_intensity: f32,
    /// Moon never casts shadows (`Moon.shadows = None`).
    pub moon_shadows: bool,

    /// `RenderSettings.ambientIntensity` and `reflectionIntensity` (0.5 at night .. 1.75 at full sun).
    pub ambient_intensity: f32,
    pub reflection_intensity: f32,
    /// Approximate skybox ambient (linear RGB, already multiplied by `ambient_intensity`).
    pub ambient_sky: [f32; 3],
    pub ambient_equator: [f32; 3],
    pub ambient_ground: [f32; 3],

    /// Fog settings in effect (`RenderSettings.fog*`). Use `fog.fog_amount(distance)`.
    pub fog: FogRender,
    /// Fog colour (alias of `fog.color`, RGBA), density (alias of `fog.density`).
    pub fog_color: [f32; 4],
    pub fog_density: f32,

    /// Procedural sky colour (linear HDR RGB): straight up, at the horizon (+X, elevation 0),
    /// representative mid-sky (+X, 45 deg elevation) and straight down.
    pub sky_color_zenith: [f32; 3],
    pub sky_color_horizon: [f32; 3],
    pub sky_color: [f32; 3],
    pub sky_color_nadir: [f32; 3],

    /// Global shader floats `_WeatherProgress` (0..1) and `_WeatherType` (0 none, 1 rain, 2 snow).
    pub weather_progress: f32,
    pub weather_type: f32,
    /// Active precipitation particle system (follows the player at +30 m up).
    pub precipitation: Option<PrefabId>,
}

/// Owns the live day/night + weather state of one game instance.
pub struct SkyState {
    pub daynight: DayNightCycle,
    pub weather: WeatherController,
    pub skybox: SkyboxParams,
}

impl SkyState {
    /// Scene configuration (`NetworkGame.unity`), initial time 0.25, offline role.
    pub fn scene_default(role: NetRole) -> Self {
        SkyState {
            daynight: DayNightCycle::scene_default(),
            weather: WeatherController::scene_default(role),
            skybox: SkyboxParams::scene_default(),
        }
    }

    /// Advance one frame. Returns the weather side-effect events (music tags, saves, ...).
    /// `net_time` is `NetworkTime.time` for pure clients; `roll` is `UnityEngine.Random.value`.
    pub fn update(
        &mut self,
        dt: f32,
        unscaled_dt: f32,
        clock_role: ClockRole,
        net: Option<NetView>,
        player_pos: [f32; 3],
        roll: &mut dyn FnMut() -> f32,
    ) -> Vec<WeatherEvent> {
        self.daynight.update(dt, clock_role);
        self.weather.update_net_server(unscaled_dt);
        self.weather.update(dt, unscaled_dt, net, player_pos, roll);
        self.weather.take_events()
    }

    /// Final values for the current live state.
    pub fn frame(&self) -> SkyFrame {
        let fog = self.weather.fog.render;
        build_frame(&self.daynight, self.daynight.time01, fog, &self.skybox, self.weather.shader_weather_progress(), self.weather.shader_weather_type, self.weather.active_precipitation().map(|p| p.0))
    }

    /// Stateless evaluation: given world time, whether it is raining (with its 0..1 progress) and
    /// the player's biome id (`BiomeId` as i32: None -1, Plains 0, Sandy 1, Taiga 2, Frozen 3),
    /// returns the converged frame (fog already fully transitioned to the preset for that biome).
    ///
    /// Scene quirk: Taiga+snow requests the `TaigaSnow` fog preset, which does not exist in the
    /// scene (mis-serialized), so the fog stays at the plain Taiga preset here.
    pub fn frame_for(&self, time01: f32, raining: bool, rain_progress01: f32, biome: i32) -> SkyFrame {
        let cfg = &self.weather.cfg;
        let entry = cfg.biome_weather.iter().find(|e| e.biome == biome);
        let kind = if raining {
            if entry.and_then(|e| e.prefab).is_some() {
                entry.map(|e| e.kind).unwrap_or(PrecipitationKind::None)
            } else {
                PrecipitationKind::None
            }
        } else {
            PrecipitationKind::None
        };
        let fc: &FogController = &self.weather.fog;
        let variant = fog_variant_for(biome, kind);
        let fog = fc
            .steady_render(variant)
            .or_else(|| fc.steady_render(fog_variant_for(biome, PrecipitationKind::None)))
            .or_else(|| fc.steady_render(FogVariant::Default))
            .unwrap_or(fc.render);
        let prog = if raining && kind != PrecipitationKind::None { clamp01(rain_progress01) } else { 0.0 };
        let wtype = if prog <= 0.0001 { 0.0 } else { kind.shader_type() };
        let prefab = if raining { entry.and_then(|e| e.prefab) } else { None };
        build_frame(&self.daynight, time01, fog, &self.skybox, prog, wtype, prefab)
    }

    /// Convenience: scene default config, offline, stateless frame.
    pub fn evaluate(time01: f32, raining: bool, rain_progress01: f32, biome: i32) -> SkyFrame {
        Self::scene_default(NetRole::OFFLINE).frame_for(time01, raining, rain_progress01, biome)
    }

    /// Config accessor for tests/tools.
    pub fn daynight_config(&self) -> &DayNightConfig {
        &self.daynight.cfg
    }
}

fn mul3(c: [f32; 3], k: f32) -> [f32; 3] {
    [c[0] * k, c[1] * k, c[2] * k]
}

fn light_color_linear(kelvin: f32) -> [f32; 3] {
    let g = color_temperature_to_rgb(kelvin);
    [srgb_to_linear(g[0]), srgb_to_linear(g[1]), srgb_to_linear(g[2])]
}

fn build_frame(dn: &DayNightCycle, time01: f32, fog: FogRender, skybox: &SkyboxParams, weather_progress: f32, weather_type: f32, precipitation: Option<PrefabId>) -> SkyFrame {
    let l: LightState = dn.lights_at(time01);
    let sun_dir = [-l.sun_forward[0], -l.sun_forward[1], -l.sun_forward[2]];
    let moon_dir = [-l.moon_forward[0], -l.moon_forward[1], -l.moon_forward[2]];
    let sun_color = light_color_linear(SUN_COLOR_TEMPERATURE_K);
    let moon_color = light_color_linear(MOON_COLOR_TEMPERATURE_K);

    // RenderSettings.sun = Sun: _LightColor0 = colour * intensity
    let light0 = mul3(sun_color, l.sun_intensity);
    let sky = |d: [f32; 3]| skybox.sample(d, sun_dir, light0);
    let zenith = sky([0.0, 1.0, 0.0]);
    let horizon = sky([1.0, 0.0, 0.0]);
    let mid = sky(norm([1.0, 1.0, 0.0]));
    let nadir = sky([0.0, -1.0, 0.0]);

    SkyFrame {
        time01,
        hour: time01 * 24.0,
        sun_dir,
        sun_forward: l.sun_forward,
        sun_rotation: l.sun_rotation,
        sun_color,
        sun_intensity: l.sun_intensity,
        sun_shadows: l.sun_shadows,
        sun_shadow_strength: SUN_SHADOW_STRENGTH,
        sun_shadow_bias: SUN_SHADOW_BIAS,
        sun_shadow_normal_bias: SUN_SHADOW_NORMAL_BIAS,
        sun_shadow_near_plane: SUN_SHADOW_NEAR_PLANE,
        moon_dir,
        moon_forward: l.moon_forward,
        moon_rotation: l.moon_rotation,
        moon_color,
        moon_intensity: l.moon_intensity,
        moon_shadows: false,
        ambient_intensity: l.ambient_intensity,
        reflection_intensity: l.reflection_intensity,
        ambient_sky: mul3(zenith, l.ambient_intensity),
        ambient_equator: mul3(horizon, l.ambient_intensity),
        ambient_ground: mul3(nadir, l.ambient_intensity),
        fog,
        fog_color: fog.color,
        fog_density: fog.density,
        sky_color_zenith: zenith,
        sky_color_horizon: horizon,
        sky_color: mid,
        sky_color_nadir: nadir,
        weather_progress,
        weather_type,
        precipitation,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::weather::{BIOME_NONE, BIOME_PLAINS, BIOME_SANDY, BIOME_TAIGA};

    #[test]
    fn noon_plains_dry() {
        let f = SkyState::evaluate(0.5, false, 0.0, BIOME_PLAINS);
        assert!((f.sun_dir[1] - 1.0).abs() < 1e-5);
        assert_eq!(f.sun_intensity, 1.5);
        assert_eq!(f.moon_intensity, 0.0);
        assert_eq!(f.ambient_intensity, 1.75);
        assert_eq!(f.sun_shadows, SunShadows::Soft);
        assert_eq!(f.fog_density, 0.003); // Plains preset
        assert_eq!(f.fog.mode, crate::weather::FogMode::ExponentialSquared);
        assert_eq!(f.sun_color, [1.0, 1.0, 1.0]);
        assert_eq!(f.weather_type, 0.0);
        assert!(f.precipitation.is_none());
        // Zenith sits at the sun, so it is dominated by the warm forward-scatter glow (HDR, not blue).
        // The Rayleigh-blue part shows 45 deg away from the zenith (sky_color = mid sample).
        assert!(f.sky_color_zenith[0] > 0.1);
        assert!(f.sky_color[2] > f.sky_color[0]);
    }

    #[test]
    fn night_is_dark_and_moonlit() {
        let f = SkyState::evaluate(0.9, false, 0.0, BIOME_NONE);
        assert_eq!(f.sun_intensity, 0.0);
        assert_eq!(f.moon_intensity, 0.1);
        assert_eq!(f.ambient_intensity, 0.5);
        assert_eq!(f.sun_shadows, SunShadows::None);
        assert!(!f.moon_shadows);
        assert!(f.moon_dir[1] > 0.5); // moon up at 21:36
        assert!(f.moon_color[2] >= f.moon_color[0]);
        let day = SkyState::evaluate(0.5, false, 0.0, BIOME_NONE);
        assert!(f.sky_color_zenith[2] < day.sky_color_zenith[2]);
        assert_eq!(f.fog_density, 0.0025); // Default preset
    }

    #[test]
    fn horizon_geometry() {
        // sunrise: sun on the horizon at the +Z... sun_dir = (0, sin(elev), -cos(elev)), elev=-90+360*t
        let f = SkyState::evaluate(0.25, false, 0.0, BIOME_NONE);
        assert!(f.sun_dir[1].abs() < 1e-5);
        assert!((f.sun_dir[2] + 1.0).abs() < 1e-5);
        let f = SkyState::evaluate(0.75, false, 0.0, BIOME_NONE);
        assert!((f.sun_dir[2] - 1.0).abs() < 1e-5);
        assert_eq!(f.hour, 18.0);
    }

    #[test]
    fn weather_and_biome_effects() {
        let rain = SkyState::evaluate(0.5, true, 0.6, BIOME_PLAINS);
        assert_eq!(rain.weather_type, 1.0);
        assert_eq!(rain.weather_progress, 0.6);
        assert_eq!(rain.fog_density, 0.01); // PlainsRain (first matching preset)
        assert_eq!(rain.precipitation, Some(PrefabId::Rain));
        assert_eq!(rain.sun_intensity, 1.5); // weather does not touch light
        let snow = SkyState::evaluate(0.5, true, 1.0, BIOME_TAIGA);
        assert_eq!(snow.weather_type, 2.0);
        assert_eq!(snow.fog_density, 0.008); // TaigaSnow missing -> Taiga
        let sandy = SkyState::evaluate(0.5, true, 1.0, BIOME_SANDY);
        assert_eq!(sandy.weather_type, 0.0);
        assert!(sandy.precipitation.is_none());
        assert_eq!(sandy.fog_density, 0.005);
    }

    #[test]
    fn live_update_runs() {
        let mut s = SkyState::scene_default(NetRole::OFFLINE);
        s.weather.player_present = true;
        s.weather.player_biome = BIOME_PLAINS;
        s.weather.initialize_from_save_or_default();
        s.weather.apply_visuals_biome_aware();
        let mut roll = || 0.99f32;
        for _ in 0..600 {
            s.update(1.0 / 60.0, 1.0 / 60.0, ClockRole::Authoritative, None, [0.0; 3], &mut roll);
        }
        let f = s.frame();
        assert!(f.time01 > 0.25 && f.time01 < 0.26);
        assert_eq!(s.daynight_config().day_length_seconds, 1200.0);
    }
}
