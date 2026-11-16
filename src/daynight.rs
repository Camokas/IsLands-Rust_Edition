//! Day/night cycle: port of `Code/Systems/DayNightCycle/DayNightController.cs`
//! (class `DayNightCycleController`), plus Unity's `AnimationCurve` (cubic Hermite) and
//! `Gradient` evaluation.
//!
//! Conventions (Unity): left-handed, Y up, +Z forward, +X right.
//! Euler order is ZXY: `Quaternion.Euler(x, y, z)` = `Qy * Qx * Qz` (Z applied first).
//! A directional light shines along its transform's +Z ("forward").
//! Time is `time01` in [0,1): 0.0 = 00:00, 0.25 = 06:00, 0.5 = 12:00 (solar noon), 0.75 = 18:00.
//! Angles are degrees unless a name ends with `_rad`.
//!
//! Serialized data (scene `NetworkGame.unity` and `Game.unity` are identical for this component,
//! script guid f647b4366b755ba44b28852316261651): see [`DayNightConfig::scene_default`].
//! Not ported: Mirror network messages (only their payload semantics, see [`NetClock`]),
//! Unity `Light` objects, music tags (the tag mapping is provided by [`time_of_day_tag`]),
//! the update-rate / change-hysteresis throttles (pure optimisation; they only suppress
//! changes of < 0.001 intensity / ~0.03 deg), shadow-resolution settings.

/// Unity `Mathf.Repeat`.
pub fn repeat(t: f32, length: f32) -> f32 {
    clamp(t - (t / length).floor() * length, 0.0, length)
}
/// Unity `Mathf.Clamp`.
pub fn clamp(v: f32, min: f32, max: f32) -> f32 {
    if v < min {
        min
    } else if v > max {
        max
    } else {
        v
    }
}
/// Unity `Mathf.Clamp01`.
pub fn clamp01(v: f32) -> f32 {
    clamp(v, 0.0, 1.0)
}
/// Unity `Mathf.Lerp` (t clamped to 0..1).
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * clamp01(t)
}
/// Unity `Mathf.Approximately`.
pub fn approximately(a: f32, b: f32) -> bool {
    (b - a).abs() < f32::max(0.000001 * f32::max(a.abs(), b.abs()), f32::MIN_POSITIVE * 8.0)
}
/// Unity `Mathf.DeltaAngle` (degrees).
pub fn delta_angle(current: f32, target: f32) -> f32 {
    let mut delta = repeat(target - current, 360.0);
    if delta > 180.0 {
        delta -= 360.0;
    }
    delta
}
/// Unity `Mathf.MoveTowards`.
pub fn move_towards(current: f32, target: f32, max_delta: f32) -> f32 {
    if (target - current).abs() <= max_delta {
        target
    } else {
        current + (target - current).signum() * max_delta
    }
}
/// Unity `Mathf.RoundToInt` (banker's rounding, like `Math.Round`).
pub fn round_to_int(v: f32) -> i32 {
    v.round_ties_even() as i32
}

// ---------------------------------------------------------------------------------------------
// Quaternion (x,y,z,w), Unity conventions
// ---------------------------------------------------------------------------------------------

/// Unity quaternion `(x, y, z, w)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quat(pub [f32; 4]);

impl Quat {
    pub const IDENTITY: Quat = Quat([0.0, 0.0, 0.0, 1.0]);

    /// `Quaternion.Euler(x, y, z)` with degrees, rotation order ZXY (Z, then X, then Y).
    pub fn euler(x_deg: f32, y_deg: f32, z_deg: f32) -> Quat {
        let d2r = std::f32::consts::PI / 180.0;
        let (hx, hy, hz) = (x_deg * d2r * 0.5, y_deg * d2r * 0.5, z_deg * d2r * 0.5);
        let qx = Quat([hx.sin(), 0.0, 0.0, hx.cos()]);
        let qy = Quat([0.0, hy.sin(), 0.0, hy.cos()]);
        let qz = Quat([0.0, 0.0, hz.sin(), hz.cos()]);
        qy.mul(qx).mul(qz)
    }
    /// Hamilton product `self * r` (apply `r` first, then `self`).
    pub fn mul(self, r: Quat) -> Quat {
        let [x1, y1, z1, w1] = self.0;
        let [x2, y2, z2, w2] = r.0;
        Quat([
            w1 * x2 + x1 * w2 + y1 * z2 - z1 * y2,
            w1 * y2 + y1 * w2 + z1 * x2 - x1 * z2,
            w1 * z2 + z1 * w2 + x1 * y2 - y1 * x2,
            w1 * w2 - x1 * x2 - y1 * y2 - z1 * z2,
        ])
    }
    /// Rotate a vector (`q * v`).
    pub fn rotate(self, v: [f32; 3]) -> [f32; 3] {
        let [qx, qy, qz, qw] = self.0;
        let (x, y, z) = (qx * 2.0, qy * 2.0, qz * 2.0);
        let (xx, yy, zz) = (qx * x, qy * y, qz * z);
        let (xy, xz, yz) = (qx * y, qx * z, qy * z);
        let (wx, wy, wz) = (qw * x, qw * y, qw * z);
        [
            (1.0 - (yy + zz)) * v[0] + (xy - wz) * v[1] + (xz + wy) * v[2],
            (xy + wz) * v[0] + (1.0 - (xx + zz)) * v[1] + (yz - wx) * v[2],
            (xz - wy) * v[0] + (yz + wx) * v[1] + (1.0 - (xx + yy)) * v[2],
        ]
    }
    /// Transform forward (+Z).
    pub fn forward(self) -> [f32; 3] {
        self.rotate([0.0, 0.0, 1.0])
    }
}

// ---------------------------------------------------------------------------------------------
// AnimationCurve
// ---------------------------------------------------------------------------------------------

/// One serialized `Keyframe` (`serializedVersion: 3`). Weighted tangents are stored but
/// not evaluated (all curves in the project use `weightedMode: 0`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Keyframe {
    pub time: f32,
    pub value: f32,
    pub in_slope: f32,
    pub out_slope: f32,
    pub tangent_mode: i32,
    pub weighted_mode: i32,
    pub in_weight: f32,
    pub out_weight: f32,
}

impl Keyframe {
    pub const fn new(time: f32, value: f32, in_slope: f32, out_slope: f32) -> Self {
        Keyframe { time, value, in_slope, out_slope, tangent_mode: 0, weighted_mode: 0, in_weight: 0.0, out_weight: 0.0 }
    }
}

/// Unity `AnimationCurve`. `pre_infinity`/`post_infinity` are the serialized
/// `m_PreInfinity`/`m_PostInfinity` (2 = ClampForever, the only value used here; evaluation
/// always clamps outside the key range).
#[derive(Clone, Debug, PartialEq)]
pub struct AnimationCurve {
    pub keys: Vec<Keyframe>,
    pub pre_infinity: i32,
    pub post_infinity: i32,
}

impl AnimationCurve {
    pub fn new(keys: Vec<Keyframe>) -> Self {
        AnimationCurve { keys, pre_infinity: 2, post_infinity: 2 }
    }
    /// `AnimationCurve.Linear(t0, v0, t1, v1)`: tangents are the secant slope.
    pub fn linear(t0: f32, v0: f32, t1: f32, v1: f32) -> Self {
        let slope = (v1 - v0) / (t1 - t0);
        AnimationCurve::new(vec![Keyframe::new(t0, v0, 0.0, slope), Keyframe::new(t1, v1, slope, 0.0)])
    }

    /// Unity `AnimationCurve.Evaluate` for non-weighted keys: clamp outside the range, cubic
    /// Hermite between keys using `outSlope` of the left key and `inSlope` of the right key;
    /// an infinite slope makes the segment constant (stepped).
    pub fn evaluate(&self, time: f32) -> f32 {
        let n = self.keys.len();
        if n == 0 {
            return 0.0;
        }
        if n == 1 {
            return self.keys[0].value;
        }
        if time <= self.keys[0].time {
            return self.keys[0].value;
        }
        if time >= self.keys[n - 1].time {
            return self.keys[n - 1].value;
        }
        // find segment: largest i with keys[i].time <= time
        let mut i = 0;
        while i + 2 < n && self.keys[i + 1].time <= time {
            i += 1;
        }
        let lhs = &self.keys[i];
        let rhs = &self.keys[i + 1];
        let dx = rhs.time - lhs.time;
        if dx <= 0.0 {
            return rhs.value;
        }
        let m1 = lhs.out_slope;
        let m2 = rhs.in_slope;
        if m1.is_infinite() || m2.is_infinite() {
            return lhs.value;
        }
        // Hermite coefficients (Unity: a*t^3 + b*t^2 + c*t + d with t = time - lhs.time)
        let dy = rhs.value - lhs.value;
        let dx2 = dx * dx;
        let a = (m1 + m2) / dx2 - 2.0 * dy / (dx2 * dx);
        let b = 3.0 * dy / dx2 - 2.0 * m1 / dx - m2 / dx;
        let c = m1;
        let d = lhs.value;
        let t = time - lhs.time;
        ((a * t + b) * t + c) * t + d
    }
}

// ---------------------------------------------------------------------------------------------
// Gradient
// ---------------------------------------------------------------------------------------------

/// Gradient colour key (`ctimeN` / `keyN.rgb`, time already converted from u16 to 0..1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GradientColorKey {
    pub color: [f32; 3],
    pub time: f32,
}
/// Gradient alpha key (`atimeN` / `keyN.a`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GradientAlphaKey {
    pub alpha: f32,
    pub time: f32,
}
/// Unity `GradientMode`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GradientMode {
    Blend,
    Fixed,
}

/// Unity `Gradient` (up to 8 colour + 8 alpha keys). Serialized times are u16/65535.
#[derive(Clone, Debug, PartialEq)]
pub struct Gradient {
    pub color_keys: Vec<GradientColorKey>,
    pub alpha_keys: Vec<GradientAlphaKey>,
    pub mode: GradientMode,
}

/// Convert a serialized gradient time (`ctime0`/`atime0`, 0..65535) to 0..1.
pub fn gradient_time(raw: u16) -> f32 {
    raw as f32 / 65535.0
}

impl Gradient {
    /// `Gradient.Evaluate(t)` -> RGBA (colour is whatever space the keys are in; no conversion).
    pub fn evaluate(&self, t: f32) -> [f32; 4] {
        let t = clamp01(t);
        let c = Self::eval_color(&self.color_keys, t, self.mode);
        let a = Self::eval_alpha(&self.alpha_keys, t, self.mode);
        [c[0], c[1], c[2], a]
    }
    fn eval_color(keys: &[GradientColorKey], t: f32, mode: GradientMode) -> [f32; 3] {
        if keys.is_empty() {
            return [1.0, 1.0, 1.0];
        }
        if t <= keys[0].time {
            return keys[0].color;
        }
        for i in 1..keys.len() {
            if t <= keys[i].time {
                if mode == GradientMode::Fixed {
                    return keys[i].color;
                }
                let (a, b) = (&keys[i - 1], &keys[i]);
                let f = (t - a.time) / (b.time - a.time);
                return [lerp(a.color[0], b.color[0], f), lerp(a.color[1], b.color[1], f), lerp(a.color[2], b.color[2], f)];
            }
        }
        keys[keys.len() - 1].color
    }
    fn eval_alpha(keys: &[GradientAlphaKey], t: f32, mode: GradientMode) -> f32 {
        if keys.is_empty() {
            return 1.0;
        }
        if t <= keys[0].time {
            return keys[0].alpha;
        }
        for i in 1..keys.len() {
            if t <= keys[i].time {
                if mode == GradientMode::Fixed {
                    return keys[i].alpha;
                }
                let (a, b) = (&keys[i - 1], &keys[i]);
                let f = (t - a.time) / (b.time - a.time);
                return lerp(a.alpha, b.alpha, f);
            }
        }
        keys[keys.len() - 1].alpha
    }
}

// ---------------------------------------------------------------------------------------------
// Config / state
// ---------------------------------------------------------------------------------------------

/// `LUT_SIZE` in the C# source.
pub const LUT_SIZE: usize = 512;
const FULL: f32 = 360.0;

/// Serialized inspector fields of `DayNightCycleController`.
#[derive(Clone, Debug)]
pub struct DayNightConfig {
    /// `DayLengthSeconds` (min 0.01). Real seconds per 24h game day.
    pub day_length_seconds: f32,
    /// `Time01` initial value.
    pub time01: f32,
    pub use_external_clock: bool,
    pub enable_network_sync: bool,
    pub sync_interval_sec: f32,
    /// `SunMaxIntensity` (Unity light intensity units).
    pub sun_max_intensity: f32,
    pub moon_max_intensity: f32,
    pub sun_curve: AnimationCurve,
    pub moon_curve: AnimationCurve,
    pub update_rate_hz: f32,
    /// `SunShadowCutoffDeg`.
    pub sun_shadow_cutoff_deg: f32,
    /// `startPhaseOffset` (serialized 0 in both scenes, so the seed-based offset is NOT applied).
    pub start_phase_offset: f32,
}

impl DayNightConfig {
    /// Values serialized in `NetworkGame.unity` / `Game.unity` (identical in both):
    /// DayLengthSeconds 1200, Time01 0.25, SunMaxIntensity 1.5, MoonMaxIntensity 0.1,
    /// SunCurve keys (0.2,0,in 0,out 9.999999) (0.3,1,in 9.999999,out 0),
    /// MoonCurve keys (0.7,0,0,9.999998) (0.8,1,9.999998,0), UpdateRateHz 60, cutoff 3.
    pub fn scene_default() -> Self {
        DayNightConfig {
            day_length_seconds: 1200.0,
            time01: 0.25,
            use_external_clock: false,
            enable_network_sync: true,
            sync_interval_sec: 1.0,
            sun_max_intensity: 1.5,
            moon_max_intensity: 0.1,
            sun_curve: AnimationCurve::new(vec![Keyframe::new(0.2, 0.0, 0.0, 9.999999), Keyframe::new(0.3, 1.0, 9.999999, 0.0)]),
            moon_curve: AnimationCurve::new(vec![Keyframe::new(0.7, 0.0, 0.0, 9.999998), Keyframe::new(0.8, 1.0, 9.999998, 0.0)]),
            update_rate_hz: 60.0,
            sun_shadow_cutoff_deg: 3.0,
            start_phase_offset: 0.0,
        }
    }
    /// Script defaults (used if a field were missing): 1800 s, Time01 0.25, 1.5/0.2,
    /// `AnimationCurve.Linear(0.20,0,0.30,1)` / `Linear(0.70,0,0.80,1)`, 10 Hz, cutoff 3.
    pub fn code_default() -> Self {
        DayNightConfig {
            day_length_seconds: 1800.0,
            time01: 0.25,
            use_external_clock: false,
            enable_network_sync: true,
            sync_interval_sec: 1.0,
            sun_max_intensity: 1.5,
            moon_max_intensity: 0.2,
            sun_curve: AnimationCurve::linear(0.20, 0.0, 0.30, 1.0),
            moon_curve: AnimationCurve::linear(0.70, 0.0, 0.80, 1.0),
            update_rate_hz: 10.0,
            sun_shadow_cutoff_deg: 3.0,
            start_phase_offset: -1.0,
        }
    }
}

/// Shadow mode applied to the sun (`LightShadows.None` / `.Soft`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SunShadows {
    None,
    Soft,
}

/// `MusicTag` values returned by `GetTimeOfDayTag`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimeOfDayTag {
    Night,
    Morning,
    Day,
    Evening,
}

/// `GetTimeOfDayTag`: hours = time01*24; <4 Night, <12 Morning, <18 Day, else Evening.
pub fn time_of_day_tag(time01: f32) -> TimeOfDayTag {
    let hours = time01 * 24.0;
    if hours < 4.0 {
        TimeOfDayTag::Night
    } else if hours < 12.0 {
        TimeOfDayTag::Morning
    } else if hours < 18.0 {
        TimeOfDayTag::Day
    } else {
        TimeOfDayTag::Evening
    }
}

/// Result of `UpdateLights()` for one instant.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightState {
    /// Sun elevation parameter `angle - 90` (degrees, may be outside [-90, 270)); the sun
    /// transform rotation is `Quaternion.Euler(elev, 0, 0)`.
    pub sun_elev_deg: f32,
    pub sun_rotation: Quat,
    pub moon_rotation: Quat,
    /// Light travel direction (transform forward, unit). Direction TO the sun is `-sun_forward`.
    pub sun_forward: [f32; 3],
    pub moon_forward: [f32; 3],
    pub sun_above_horizon: bool,
    pub moon_above_horizon: bool,
    /// LUT-sampled curve multipliers after the below-horizon zeroing (0..1).
    pub sun_mul: f32,
    pub moon_mul: f32,
    /// Light intensities (Unity intensity units: SunMaxIntensity * mul).
    pub sun_intensity: f32,
    pub moon_intensity: f32,
    pub sun_shadows: SunShadows,
    /// `RenderSettings.ambientIntensity` and `reflectionIntensity`: Lerp(0.5, 1.75, sunMul).
    pub ambient_intensity: f32,
    pub reflection_intensity: f32,
    pub tag: TimeOfDayTag,
}

/// Payload of `WorldTimeSyncMsg` as stored by a client (`OnWorldTimeSyncMsg`).
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct NetClock {
    pub active: bool,
    pub frozen: bool,
    /// `lastServerTime` (`NetworkTime.time` stamp of the message, seconds, f64).
    pub last_server_time: f64,
    /// `lastServerTime01`.
    pub last_server_time01: f32,
}

/// How the clock advances in `Update` (derived from NetworkServer/NetworkClient state).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ClockRole {
    /// Single player, host or dedicated server: `Time01 += dt * invDay` unless `UseExternalClock`.
    Authoritative,
    /// Pure client with an active sync (`EnableNetworkSync && NetworkClient.active && netSyncActive`):
    /// time is extrapolated from the last message using `net_time` (= `NetworkTime.time`).
    NetClient { net_time: f64 },
}

/// The day/night controller state.
#[derive(Clone, Debug)]
pub struct DayNightCycle {
    pub cfg: DayNightConfig,
    /// Current `Time01`, 0..1.
    pub time01: f32,
    /// `UseExternalClock` (true = frozen).
    pub use_external_clock: bool,
    pub day_length_seconds: f32,
    inv_day: f32,
    sun_lut: Vec<f32>,
    moon_lut: Vec<f32>,
    update_timer: f32,
    pub net: NetClock,
}

impl DayNightCycle {
    /// `Initialize()` with `startPhaseOffset` handling: if the serialized offset is < 0 the
    /// offset is derived from `world_seed` (`SettingsSaver.CurrentWorldSettings.Seed`), see
    /// [`start_phase_from_seed`]; the scenes serialize 0 so none is applied.
    pub fn new(mut cfg: DayNightConfig, world_seed: i32) -> Self {
        let mut time01 = cfg.time01;
        if cfg.start_phase_offset < 0.0 {
            cfg.start_phase_offset = start_phase_from_seed(world_seed);
            time01 = repeat(time01 + cfg.start_phase_offset, 1.0);
        }
        let mut s = DayNightCycle {
            day_length_seconds: cfg.day_length_seconds,
            use_external_clock: cfg.use_external_clock,
            inv_day: 1.0,
            sun_lut: vec![0.0; LUT_SIZE],
            moon_lut: vec![0.0; LUT_SIZE],
            update_timer: 0.0,
            net: NetClock::default(),
            time01,
            cfg,
        };
        s.cache();
        s.rebuild_lut();
        s
    }
    /// `new(DayNightConfig::scene_default(), 0)`.
    pub fn scene_default() -> Self {
        Self::new(DayNightConfig::scene_default(), 0)
    }

    fn cache(&mut self) {
        self.inv_day = if approximately(self.day_length_seconds, 0.0) { 1.0 } else { 1.0 / self.day_length_seconds };
    }
    fn rebuild_lut(&mut self) {
        for i in 0..LUT_SIZE {
            let t = i as f32 / (LUT_SIZE - 1) as f32;
            self.sun_lut[i] = clamp01(self.cfg.sun_curve.evaluate(t));
            self.moon_lut[i] = clamp01(self.cfg.moon_curve.evaluate(t));
        }
    }
    fn sample_index(t01: f32) -> usize {
        let idx = round_to_int(t01 * (LUT_SIZE - 1) as f32);
        idx.clamp(0, LUT_SIZE as i32 - 1) as usize
    }
    /// 512-entry LUT sample for the sun curve (`sunLUT[SampleIndex(t01)]`).
    pub fn sun_lut_at(&self, t01: f32) -> f32 {
        self.sun_lut[Self::sample_index(t01)]
    }
    pub fn moon_lut_at(&self, t01: f32) -> f32 {
        self.moon_lut[Self::sample_index(t01)]
    }

    /// `Update()` clock part + tick throttle. Returns true when the light tick fires
    /// (`updateTimer >= 1/max(1, UpdateRateHz)`), i.e. when `UpdateLights()` /
    /// `Time01Ticked` would run this frame. `dt` = `Time.deltaTime` (seconds).
    pub fn update(&mut self, dt: f32, role: ClockRole) -> bool {
        match role {
            ClockRole::NetClient { net_time } if self.cfg.enable_network_sync && self.net.active => {
                if self.net.frozen {
                    self.time01 = self.net.last_server_time01;
                } else {
                    let d = net_time - self.net.last_server_time;
                    let t01 = self.net.last_server_time01 + (d * self.inv_day as f64) as f32;
                    self.time01 = repeat(t01, 1.0);
                }
            }
            _ => {
                if !self.use_external_clock {
                    self.time01 = repeat(self.time01 + dt * self.inv_day, 1.0);
                }
            }
        }
        self.update_timer += dt;
        let tick = 1.0 / f32::max(1.0, self.cfg.update_rate_hz);
        if self.update_timer < tick {
            return false;
        }
        self.update_timer = 0.0;
        true
    }

    /// `AdvanceByTicks`.
    pub fn advance_by_ticks(&mut self, ticks: i32, ticks_per_day: i32) {
        if ticks_per_day <= 0 {
            return;
        }
        let dt01 = ticks as f32 / ticks_per_day as f32;
        self.time01 = repeat(self.time01 + dt01, 1.0);
    }
    /// `SetTimeExternal01` (chat command `>clock HH[:MM]`; the caller freezes separately if wanted).
    pub fn set_time_external01(&mut self, t01: f32) {
        self.time01 = repeat(t01, 1.0);
    }
    /// `SetClockFrozen`.
    pub fn set_clock_frozen(&mut self, frozen: bool) {
        self.use_external_clock = frozen;
    }
    /// `ApplyDayLengthSeconds` (`Max(0.01, seconds)`; chat command clamps to >= 60 before).
    pub fn apply_day_length_seconds(&mut self, seconds: f32) {
        self.day_length_seconds = f32::max(0.01, seconds);
        self.cache();
    }
    /// `OnWorldTimeSyncMsg` (client side).
    pub fn on_world_time_sync(&mut self, time01: f32, day_length_sec: f32, frozen: bool, server_time: f64) {
        if !self.cfg.enable_network_sync {
            return;
        }
        self.net.active = true;
        self.net.frozen = frozen;
        self.net.last_server_time = server_time;
        self.net.last_server_time01 = repeat(time01, 1.0);
        if !approximately(self.day_length_seconds, day_length_sec) {
            self.apply_day_length_seconds(day_length_sec);
        }
        self.use_external_clock = frozen;
    }
    /// `ServerBroadcastTime` payload `(time01, dayLengthSec, frozen)`.
    pub fn sync_payload(&self) -> (f32, f32, bool) {
        (self.time01, self.day_length_seconds, self.use_external_clock)
    }

    /// `UpdateLights()` evaluated at the current `time01` (without the change-hysteresis).
    pub fn lights(&self) -> LightState {
        self.lights_at(self.time01)
    }

    /// `UpdateLights()` evaluated at an arbitrary `time01`.
    pub fn lights_at(&self, time01: f32) -> LightState {
        let angle = time01 * FULL;
        let elev = angle - 90.0;

        let sun_rot = Quat::euler(elev, 0.0, 0.0);
        let moon_rot = sun_rot.mul(Quat::euler(180.0, 0.0, 0.0));
        let sun_fwd = sun_rot.forward();
        let moon_fwd = moon_rot.forward();

        let idx = Self::sample_index(time01);
        let mut sun_mul = self.sun_lut[idx];
        let mut moon_mul = self.moon_lut[idx];

        // Vector3.Dot(forward, Vector3.down) > 0
        let sun_above = -sun_fwd[1] > 0.0;
        let moon_above = -moon_fwd[1] > 0.0;
        if !sun_above {
            sun_mul = 0.0;
        }
        if !moon_above {
            moon_mul = 0.0;
        }

        let sun_intensity = self.cfg.sun_max_intensity * sun_mul;
        let moon_intensity = self.cfg.moon_max_intensity * moon_mul;

        let sun_angle_above = 90.0 - delta_angle(elev, 90.0).abs();
        let sun_shadows = if sun_above && sun_angle_above > self.cfg.sun_shadow_cutoff_deg { SunShadows::Soft } else { SunShadows::None };

        let sky_intensity = lerp(0.5, 1.75, sun_mul);

        LightState {
            sun_elev_deg: elev,
            sun_rotation: sun_rot,
            moon_rotation: moon_rot,
            sun_forward: sun_fwd,
            moon_forward: moon_fwd,
            sun_above_horizon: sun_above,
            moon_above_horizon: moon_above,
            sun_mul,
            moon_mul,
            sun_intensity,
            moon_intensity,
            sun_shadows,
            ambient_intensity: sky_intensity,
            reflection_intensity: sky_intensity,
            tag: time_of_day_tag(time01),
        }
    }
}

/// `startPhaseOffset = ((uint)(seed * 2654435761u) & 0x00FFFFFF) / 16777216f`
/// (the multiplication is done in 64-bit by C# promotion then truncated to uint: same as u32 wrapping).
pub fn start_phase_from_seed(seed: i32) -> f32 {
    let v = (seed as u32).wrapping_mul(2654435761u32);
    (v & 0x00FF_FFFF) as f32 / 16777216.0
}

/// `ResolveIsNight` as used by NPC_Manager (`nightStartsAtHour`=18, `dayStartsAtHour`=6 in scene).
pub fn is_night(time01: f32, night_start_hour: f32, day_start_hour: f32) -> bool {
    let hours = repeat(time01 * 24.0, 24.0);
    let night_start = repeat(night_start_hour, 24.0);
    let day_start = repeat(day_start_hour, 24.0);
    if approximately(night_start, day_start) {
        return false;
    }
    if night_start > day_start {
        hours >= night_start || hours < day_start
    } else {
        hours >= night_start && hours < day_start
    }
}

/// Unity `Mathf.CorrelatedColorTemperatureToRGB` approximation (Tanner Helland fit, valid
/// 1000..40000 K). Returns gamma-space sRGB 0..1. The exact native curve is not available in
/// source; error is a few percent. The scene sun is 6600 K (=white) and the moon 15000 K.
pub fn color_temperature_to_rgb(kelvin: f32) -> [f32; 3] {
    let t = clamp(kelvin, 1000.0, 40000.0) / 100.0;
    let r = if t <= 66.0 { 255.0 } else { 329.698727446 * (t - 60.0).powf(-0.1332047592) };
    let g = if t <= 66.0 { 99.4708025861 * t.ln() - 161.1195681661 } else { 288.1221695283 * (t - 60.0).powf(-0.0755148492) };
    let b = if t >= 66.0 {
        255.0
    } else if t <= 19.0 {
        0.0
    } else {
        138.5177312231 * (t - 10.0).ln() - 305.0447927307
    };
    [clamp(r, 0.0, 255.0) / 255.0, clamp(g, 0.0, 255.0) / 255.0, clamp(b, 0.0, 255.0) / 255.0]
}

/// Light settings from the scene (`Light` components 410087040 = Sun, 967569213 = Moon):
/// directional, `m_Color` white, colour temperature enabled (sun 6600 K, moon 15000 K),
/// shadow strength 0.5, bias 0.05, normal bias 0.4, near plane 0.2; Soft shadows are set at
/// runtime for the sun, Moon shadows None. Starting intensity 0 (overwritten by the script).
pub const SUN_COLOR_TEMPERATURE_K: f32 = 6600.0;
pub const MOON_COLOR_TEMPERATURE_K: f32 = 15000.0;
pub const SUN_SHADOW_STRENGTH: f32 = 0.5;
pub const SUN_SHADOW_BIAS: f32 = 0.05;
pub const SUN_SHADOW_NORMAL_BIAS: f32 = 0.4;
pub const SUN_SHADOW_NEAR_PLANE: f32 = 0.2;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curve_hermite_and_clamp() {
        let c = DayNightConfig::scene_default().sun_curve;
        assert_eq!(c.evaluate(0.0), 0.0);
        assert_eq!(c.evaluate(0.2), 0.0);
        assert_eq!(c.evaluate(0.5), 1.0);
        let mid = c.evaluate(0.25);
        assert!((mid - 0.5).abs() < 1e-5, "{mid}");
        let l = AnimationCurve::linear(0.2, 0.0, 0.3, 1.0);
        assert!((l.evaluate(0.27) - 0.7).abs() < 1e-5);
        let s = AnimationCurve::new(vec![Keyframe::new(0.0, 1.0, 0.0, f32::INFINITY), Keyframe::new(1.0, 5.0, 0.0, 0.0)]);
        assert_eq!(s.evaluate(0.99), 1.0);
        let e = AnimationCurve::new(vec![Keyframe::new(0.0, 0.0, 0.0, 0.0), Keyframe::new(1.0, 1.0, 0.0, 0.0)]);
        assert!((e.evaluate(0.5) - 0.5).abs() < 1e-6);
        assert!((e.evaluate(0.25) - 0.15625).abs() < 1e-6);
    }

    #[test]
    fn gradient_eval() {
        // snow colour-over-lifetime from NetworkGame.unity: white, alpha 1 -> 0 from t=55319/65535
        let g = Gradient {
            color_keys: vec![GradientColorKey { color: [1.0; 3], time: 0.0 }, GradientColorKey { color: [1.0; 3], time: 1.0 }],
            alpha_keys: vec![GradientAlphaKey { alpha: 1.0, time: gradient_time(55319) }, GradientAlphaKey { alpha: 0.0, time: 1.0 }],
            mode: GradientMode::Blend,
        };
        assert_eq!(g.evaluate(0.0)[3], 1.0);
        assert_eq!(g.evaluate(0.5)[3], 1.0);
        assert_eq!(g.evaluate(1.0)[3], 0.0);
        let mid = (gradient_time(55319) + 1.0) * 0.5;
        assert!((g.evaluate(mid)[3] - 0.5).abs() < 1e-4);
    }

    #[test]
    fn noon_midnight_dawn() {
        let dn = DayNightCycle::scene_default();
        let l = dn.lights_at(0.5);
        assert!(l.sun_above_horizon && !l.moon_above_horizon);
        assert!((l.sun_forward[1] + 1.0).abs() < 1e-5);
        assert_eq!(l.sun_mul, 1.0);
        assert_eq!(l.sun_intensity, 1.5);
        assert_eq!(l.moon_intensity, 0.0);
        assert_eq!(l.sun_shadows, SunShadows::Soft);
        assert_eq!(l.ambient_intensity, 1.75);
        assert_eq!(l.tag, TimeOfDayTag::Day);
        // 0.9: moon above, curve saturated -> 0.1 (MoonMaxIntensity)
        let l = dn.lights_at(0.9);
        assert!(l.moon_above_horizon && !l.sun_above_horizon);
        assert_eq!(l.moon_intensity, 0.1);
        assert_eq!(l.sun_intensity, 0.0);
        assert_eq!(l.ambient_intensity, 0.5);
        assert_eq!(l.sun_shadows, SunShadows::None);
        assert_eq!(l.tag, TimeOfDayTag::Evening);
        // 0.1: moon above horizon but MoonCurve clamps to 0 before t=0.7 -> dark
        let l = dn.lights_at(0.1);
        assert!(l.moon_above_horizon);
        assert_eq!(l.moon_intensity, 0.0);
        assert_eq!(l.tag, TimeOfDayTag::Night);
        // just after sunrise (0.26): LUT index round(0.26*511)=133 -> t=133/511
        let l = dn.lights_at(0.26);
        let t = 133.0f32 / 511.0;
        let expect = (t - 0.2) * 10.0;
        assert!((l.sun_mul - expect).abs() < 1e-4, "{} vs {}", l.sun_mul, expect);
        assert!(l.sun_above_horizon);
        assert!(!dn.lights_at(0.75).sun_above_horizon);
    }

    #[test]
    fn rotation_convention() {
        let q = Quat::euler(0.0, 0.0, 0.0);
        assert_eq!(q.forward(), [0.0, 0.0, 1.0]);
        let f = Quat::euler(90.0, 0.0, 0.0).forward();
        assert!((f[1] + 1.0).abs() < 1e-6 && f[2].abs() < 1e-6);
        let f = Quat::euler(0.0, 90.0, 0.0).forward();
        assert!((f[0] - 1.0).abs() < 1e-6);
    }

    #[test]
    fn clock_and_sync() {
        let mut dn = DayNightCycle::scene_default();
        assert_eq!(dn.time01, 0.25);
        let mut ticks = 0;
        for _ in 0..120 {
            if dn.update(1.0, ClockRole::Authoritative) {
                ticks += 1;
            }
        }
        assert_eq!(ticks, 120);
        assert!((dn.time01 - 0.35).abs() < 1e-4);
        dn.set_clock_frozen(true);
        dn.update(10.0, ClockRole::Authoritative);
        assert!((dn.time01 - 0.35).abs() < 1e-4);
        dn.set_time_external01(1.25);
        assert!((dn.time01 - 0.25).abs() < 1e-6);
        let mut c = DayNightCycle::scene_default();
        c.on_world_time_sync(0.5, 1200.0, false, 100.0);
        c.update(0.016, ClockRole::NetClient { net_time: 220.0 });
        assert!((c.time01 - 0.6).abs() < 1e-5);
        c.on_world_time_sync(0.5, 600.0, true, 100.0);
        assert_eq!(c.day_length_seconds, 600.0);
        c.update(0.016, ClockRole::NetClient { net_time: 220.0 });
        assert_eq!(c.time01, 0.5);
        dn.apply_day_length_seconds(0.0);
        assert_eq!(dn.day_length_seconds, 0.01);
    }

    #[test]
    fn misc_helpers() {
        assert_eq!(start_phase_from_seed(0), 0.0);
        let s = start_phase_from_seed(12345);
        let v = (12345u64 * 2654435761u64) as u32 & 0x00FF_FFFF;
        assert_eq!(s, v as f32 / 16777216.0);
        assert!(is_night(0.9, 18.0, 6.0) && is_night(0.1, 18.0, 6.0) && !is_night(0.5, 18.0, 6.0));
        assert_eq!(time_of_day_tag(0.1), TimeOfDayTag::Night);
        assert_eq!(time_of_day_tag(0.3), TimeOfDayTag::Morning);
        assert_eq!(time_of_day_tag(0.74), TimeOfDayTag::Day);
        assert_eq!(time_of_day_tag(0.75), TimeOfDayTag::Evening);
        assert_eq!(delta_angle(350.0, 10.0), 20.0);
        assert_eq!(round_to_int(255.5), 256);
        assert_eq!(round_to_int(256.5), 256);
        let w = color_temperature_to_rgb(SUN_COLOR_TEMPERATURE_K);
        assert_eq!(w, [1.0, 1.0, 1.0]);
        let m = color_temperature_to_rgb(MOON_COLOR_TEMPERATURE_K);
        assert!(m[2] == 1.0 && m[0] < m[1] && m[1] < 1.0);
    }
}
