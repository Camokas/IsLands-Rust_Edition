//! Weather: port of `Code/Systems/Weather/{WeatherController,WeatherNetState,FogWorldController,
//! RainDropColliderTracker}.cs`. Pure logic, no Mirror and no particle objects.
//!
//! What the C# actually does (there is no "weather state machine" beyond this):
//! * Weather is a boolean `isRaining` plus a float progress 0..1 that ramps towards 1 (raining) or
//!   0 (dry) at `rainProgressSpeed` per second. The kind of precipitation (None/Rain/Snow) is
//!   derived from the biome of the player (`biomeWeather` table), the same flag drives both.
//! * Every `checkPeriodMinutes` (5 min of real unscaled time) a random roll toggles rain
//!   (`enableChance` 0.1 when dry, `disableChance` 0.3 when raining in the scene). The roll is
//!   `UnityEngine.Random.value` (unseeded, not reproducible): this port takes the roll as a
//!   closure argument; it is only called when Unity would call it.
//! * Weather does NOT modify the sun, moon or ambient light. It only (a) sets the global shader
//!   floats `_WeatherProgress` / `_WeatherType` (wet/snow look on world materials), (b) enables a
//!   particle prefab (rain/snow) that follows the player, (c) switches the fog preset, (d) fires
//!   sound/music events. Wind does not exist in the code.
//! * Multiplayer: the server owns [`WeatherNetState`] (`isRaining`, `rainProgress01`, ramp speed 0.5/s
//!   in the scene); pure clients just mirror those two values.
//!
//! Units: seconds, Unity world metres, colours linear-in-the-same-space-as-serialized (the YAML
//! colours are used as-is, like `RenderSettings.fogColor` does).
//! Biome ids (`BiomeId` enum): None=-1, Plains=0, Sandy=1, Taiga=2, Frozen=3.

use crate::daynight::{approximately, clamp01, lerp, move_towards};

pub const BIOME_NONE: i32 = -1;
pub const BIOME_PLAINS: i32 = 0;
pub const BIOME_SANDY: i32 = 1;
pub const BIOME_TAIGA: i32 = 2;
pub const BIOME_FROZEN: i32 = 3;

/// `PrecipitationKind`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrecipitationKind {
    None,
    Rain,
    Snow,
}

impl PrecipitationKind {
    /// Value written to the global shader float `_WeatherType` (0 none, 1 rain, 2 snow).
    pub fn shader_type(self) -> f32 {
        match self {
            PrecipitationKind::None => 0.0,
            PrecipitationKind::Rain => 1.0,
            PrecipitationKind::Snow => 2.0,
        }
    }
}

/// Which of the two scene precipitation objects (`Rain` / `Snow` under the Weather object).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrefabId {
    Rain,
    Snow,
}

/// `BiomeWeatherEntry` (biome, prefab (None = no prefab assigned), kind).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BiomeWeatherEntry {
    pub biome: i32,
    pub prefab: Option<PrefabId>,
    pub kind: PrecipitationKind,
}

/// Serialized fields of `WeatherController` (scene values; see [`WeatherConfig::scene_default`]).
#[derive(Clone, Debug)]
pub struct WeatherConfig {
    /// `rainProgressSpeed` (progress units / s). Scene: 0.01 (code default 0.5).
    pub rain_progress_speed: f32,
    pub start_raining_on_new_world: bool,
    /// `checkPeriodMinutes` (min 0.1).
    pub check_period_minutes: f32,
    pub use_unscaled_time: bool,
    pub enable_chance: f32,
    pub disable_chance: f32,
    pub auto_toggle_enabled: bool,
    pub biome_weather: Vec<BiomeWeatherEntry>,
    pub use_network_state_in_multiplayer: bool,
    /// `playerOffset`: precipitation root = player position + offset.
    pub player_offset: [f32; 3],
    /// `followUpdateRate` seconds between root position updates.
    pub follow_update_rate: f32,
}

impl WeatherConfig {
    /// Values serialized on the Weather object in `NetworkGame.unity` (Game.unity identical
    /// except `playerOverride`): speed 0.01, period 5 min, enable 0.1, disable 0.3, offset (0,30,0).
    /// Mapping: None(-1)->Rain prefab/Rain, Plains->Rain prefab/Rain, Sandy->no prefab/None,
    /// Taiga->Snow prefab/Snow, Frozen->Snow prefab/Snow.
    pub fn scene_default() -> Self {
        WeatherConfig {
            rain_progress_speed: 0.01,
            start_raining_on_new_world: false,
            check_period_minutes: 5.0,
            use_unscaled_time: true,
            enable_chance: 0.1,
            disable_chance: 0.3,
            auto_toggle_enabled: true,
            biome_weather: vec![
                BiomeWeatherEntry { biome: BIOME_NONE, prefab: Some(PrefabId::Rain), kind: PrecipitationKind::Rain },
                BiomeWeatherEntry { biome: BIOME_PLAINS, prefab: Some(PrefabId::Rain), kind: PrecipitationKind::Rain },
                BiomeWeatherEntry { biome: BIOME_SANDY, prefab: None, kind: PrecipitationKind::None },
                BiomeWeatherEntry { biome: BIOME_TAIGA, prefab: Some(PrefabId::Snow), kind: PrecipitationKind::Snow },
                BiomeWeatherEntry { biome: BIOME_FROZEN, prefab: Some(PrefabId::Snow), kind: PrecipitationKind::Snow },
            ],
            use_network_state_in_multiplayer: true,
            player_offset: [0.0, 30.0, 0.0],
            follow_update_rate: 0.25,
        }
    }
}

/// Mirror role. `client_active`/`server_active` = `NetworkClient.active`/`NetworkServer.active`.
/// Offline: both false. Host: both true. Dedicated server: only server. Pure client: only client.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct NetRole {
    pub client_active: bool,
    pub server_active: bool,
}
impl NetRole {
    pub const OFFLINE: NetRole = NetRole { client_active: false, server_active: false };
    pub const HOST: NetRole = NetRole { client_active: true, server_active: true };
    pub const SERVER: NetRole = NetRole { client_active: false, server_active: true };
    pub const CLIENT: NetRole = NetRole { client_active: true, server_active: false };
    pub fn is_pure_client(self) -> bool {
        self.client_active && !self.server_active
    }
}

/// `SaveManager.WeatherSnapshot`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WeatherSnapshot {
    pub is_raining: bool,
    pub rain_progress: f32,
}

/// `SoundsController` music tags touched by the weather.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WeatherMusicTag {
    Rain,
    Snow,
}

/// Side effects the C# performs on other systems; drain with [`WeatherController::take_events`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WeatherEvent {
    /// `WeatherChanged?.Invoke(isRaining)`.
    WeatherChanged(bool),
    /// `SaveManager.CaptureWeather(snapshot)`.
    SaveSnapshot(WeatherSnapshot),
    /// `SoundsController.SuggestMusicTag`.
    SuggestMusicTag(WeatherMusicTag),
    /// `SoundsController.RemoveMusicTag`.
    RemoveMusicTag(WeatherMusicTag),
    PlayRainLoop,
    StopRainLoop,
}

/// Server-side `WeatherNetState` (replicated values `isRaining`, `rainProgress01`).
#[derive(Clone, Debug)]
pub struct WeatherNetState {
    pub is_raining: bool,
    pub rain_progress01: f32,
    /// `progressSpeed` (scene 0.5).
    pub progress_speed: f32,
}

impl WeatherNetState {
    pub fn new(progress_speed: f32) -> Self {
        WeatherNetState { is_raining: false, rain_progress01: 0.0, progress_speed }
    }
    pub fn scene_default() -> Self {
        Self::new(0.5)
    }
    /// `[ServerCallback] Update`, with `dt = Time.unscaledDeltaTime`.
    pub fn update_server(&mut self, dt: f32) {
        let target = if self.is_raining { 1.0 } else { 0.0 };
        if approximately(self.rain_progress01, target) {
            return;
        }
        self.rain_progress01 = move_towards(self.rain_progress01, target, self.progress_speed * dt);
        self.rain_progress01 = clamp01(self.rain_progress01);
    }
    pub fn server_set_raining(&mut self, value: bool) {
        self.is_raining = value;
    }
    pub fn server_set_progress_instant(&mut self, p01: f32) {
        self.rain_progress01 = clamp01(p01);
    }
}

/// Client view of the replicated state (what `WeatherNetState` exposes to `WeatherController`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NetView {
    pub is_raining: bool,
    pub rain_progress01: f32,
}

// ---------------------------------------------------------------------------------------------
// Fog
// ---------------------------------------------------------------------------------------------

/// `FogWorldController.FogVariant` (serialized as int).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FogVariant {
    None = 0,
    Default = 1,
    Plains = 2,
    Taiga = 3,
    Sandy = 4,
    Frozen = 5,
    PlainsRain = 6,
    TaigaSnow = 7,
}

/// Unity `FogMode` serialized ints: Linear=1, Exponential=2, ExponentialSquared=3.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FogMode {
    Linear = 1,
    Exponential = 2,
    ExponentialSquared = 3,
}

/// `FogPreset`. `color` RGBA as serialized.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FogPreset {
    pub variant: FogVariant,
    pub enable_fog: bool,
    pub color: [f32; 4],
    pub mode: FogMode,
    /// Used for Exponential / ExponentialSquared (1/metre).
    pub density: f32,
    /// Used for Linear (metres).
    pub start_distance: f32,
    pub end_distance: f32,
}

/// `RenderSettings` fog fields as the fog controller leaves them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FogRender {
    pub fog: bool,
    pub mode: FogMode,
    pub color: [f32; 4],
    pub density: f32,
    pub start_distance: f32,
    pub end_distance: f32,
}

impl FogRender {
    /// Fog blend factor in [0,1] where 1 = fully fogged, as Unity's fog shader functions:
    /// Linear `1 - (end - z)/(end - start)`, Exp `1 - exp(-d z)`, Exp2 `1 - exp(-(d z)^2)`.
    /// `z` = eye-space distance in metres. Returns 0 if fog is disabled.
    pub fn fog_amount(&self, z: f32) -> f32 {
        if !self.fog {
            return 0.0;
        }
        let f = match self.mode {
            FogMode::Linear => {
                let denom = self.end_distance - self.start_distance;
                clamp01((self.end_distance - z) / denom)
            }
            FogMode::Exponential => clamp01((-(self.density * z) * std::f32::consts::LOG2_E).exp2()),
            FogMode::ExponentialSquared => {
                let x = self.density * z;
                clamp01((-(x * x) * std::f32::consts::LOG2_E).exp2())
            }
        };
        1.0 - f
    }
}

struct FogTransition {
    target: FogPreset,
    duration: f32,
    time: f32,
    start_color: [f32; 4],
    start_density: f32,
    start_start: f32,
    start_end: f32,
}

/// `FogWorldController` (scene instance: presets listed in [`FogController::scene_default`]).
pub struct FogController {
    pub default_transition_duration: f32,
    pub presets: Vec<FogPreset>,
    pub current_variant: FogVariant,
    pub render: FogRender,
    /// `Time.deltaTime` used for the first coroutine step when a switch happens; set by owner.
    pub frame_dt: f32,
    transition: Option<FogTransition>,
}

fn color_lerp(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    [lerp(a[0], b[0], t), lerp(a[1], b[1], t), lerp(a[2], b[2], t), lerp(a[3], b[3], t)]
}

impl FogController {
    /// `Awake`: first preset applied instantly, `CurrentVariant = presets[0].variant`.
    pub fn new(default_transition_duration: f32, presets: Vec<FogPreset>) -> Self {
        let mut render = FogRender {
            fog: true,
            mode: FogMode::Exponential,
            color: [0.5, 0.5, 0.5, 1.0],
            density: 0.0025,
            start_distance: 0.0,
            end_distance: 300.0,
        };
        let mut current = FogVariant::None;
        if let Some(p) = presets.first() {
            Self::apply_instant_to(&mut render, p);
            current = p.variant;
        }
        FogController { default_transition_duration, presets, current_variant: current, render, frame_dt: 0.0, transition: None }
    }

    /// The 7 presets serialized on the Weather object (NetworkGame.unity & Game.unity), transition 20 s.
    /// NOTE (faithful quirk): the 7th preset is serialized with variant 6 (PlainsRain) instead of
    /// 7 (TaigaSnow). `FindPreset` returns the first match, so PlainsRain resolves to the 6th
    /// preset (density 0.01) and TaigaSnow is never found (the switch is skipped with a warning).
    pub fn scene_default() -> Self {
        let p = |variant, color: [f32; 3], density, s, e| FogPreset {
            variant,
            enable_fog: true,
            color: [color[0], color[1], color[2], 1.0],
            mode: FogMode::ExponentialSquared,
            density,
            start_distance: s,
            end_distance: e,
        };
        Self::new(
            20.0,
            vec![
                p(FogVariant::Default, [1.0, 1.0, 1.0], 0.0025, 0.5, 1.0),
                p(FogVariant::Plains, [1.0, 1.0, 1.0], 0.003, 0.5, 1.0),
                p(FogVariant::Taiga, [0.8254717, 1.0, 0.91538024], 0.008, 0.1, 1.0),
                p(FogVariant::Sandy, [0.97408575, 1.0, 0.5801887], 0.005, 0.5, 1.0),
                p(FogVariant::Frozen, [0.8349056, 0.85756564, 1.0], 0.01, 0.5, 1.0),
                p(FogVariant::PlainsRain, [1.0, 1.0, 1.0], 0.01, 20.0, 50.0),
                p(FogVariant::PlainsRain, [1.0, 1.0, 1.0], 0.05, 20.0, 50.0), // serialized as 6, intended TaigaSnow
            ],
        )
    }

    fn apply_instant_to(r: &mut FogRender, p: &FogPreset) {
        r.fog = p.enable_fog;
        r.mode = p.mode;
        r.color = p.color;
        if p.mode == FogMode::Linear {
            r.start_distance = p.start_distance;
            r.end_distance = p.end_distance;
        } else {
            r.density = p.density;
        }
    }

    /// `FindPreset`: first preset with that variant.
    pub fn find_preset(&self, variant: FogVariant) -> Option<&FogPreset> {
        self.presets.iter().find(|p| p.variant == variant)
    }

    /// `SwitchPreset(variant)` with the default transition duration. Returns false if no preset
    /// exists (C# logs a warning and leaves everything unchanged).
    pub fn switch_preset(&mut self, variant: FogVariant) -> bool {
        let d = self.default_transition_duration;
        self.switch_preset_with(variant, d)
    }

    /// `SwitchPreset(variant, duration)`; `duration <= 0` applies instantly.
    pub fn switch_preset_with(&mut self, variant: FogVariant, duration: f32) -> bool {
        let preset = match self.find_preset(variant) {
            Some(p) => *p,
            None => return false,
        };
        self.current_variant = variant;
        // StartTransition
        self.transition = None;
        if duration <= 0.0 {
            Self::apply_instant_to(&mut self.render, &preset);
        } else {
            let r = self.render;
            self.render.fog = r.fog || preset.enable_fog;
            self.render.mode = preset.mode;
            self.transition = Some(FogTransition {
                target: preset,
                duration,
                time: 0.0,
                start_color: r.color,
                start_density: r.density,
                start_start: r.start_distance,
                start_end: r.end_distance,
            });
            let dt = self.frame_dt;
            self.step_transition(dt); // coroutine runs its first iteration immediately
        }
        true
    }

    /// Advance the transition coroutine by one frame (`dt` = `Time.deltaTime`).
    pub fn update(&mut self, dt: f32) {
        self.frame_dt = dt;
        self.step_transition(dt);
    }

    fn step_transition(&mut self, dt: f32) {
        let finished;
        if let Some(tr) = self.transition.as_mut() {
            if tr.time < tr.duration {
                let t = tr.time / tr.duration;
                self.render.color = color_lerp(tr.start_color, tr.target.color, t);
                if tr.target.mode == FogMode::Linear {
                    self.render.start_distance = lerp(tr.start_start, tr.target.start_distance, t);
                    self.render.end_distance = lerp(tr.start_end, tr.target.end_distance, t);
                } else {
                    self.render.density = lerp(tr.start_density, tr.target.density, t);
                }
                tr.time += dt;
                finished = false;
            } else {
                Self::apply_instant_to(&mut self.render, &tr.target);
                finished = true;
            }
        } else {
            return;
        }
        if finished {
            self.transition = None;
        }
    }

    pub fn is_transitioning(&self) -> bool {
        self.transition.is_some()
    }

    /// `RestoreFogFromSave`: `SwitchPreset(v, 0)` if `v` is defined and not None.
    pub fn restore_from_save(&mut self, saved_variant_int: i32) {
        let v = match saved_variant_int {
            1 => FogVariant::Default,
            2 => FogVariant::Plains,
            3 => FogVariant::Taiga,
            4 => FogVariant::Sandy,
            5 => FogVariant::Frozen,
            6 => FogVariant::PlainsRain,
            7 => FogVariant::TaigaSnow,
            _ => return,
        };
        self.switch_preset_with(v, 0.0);
    }

    /// Converged fog for `variant` (what `render` reaches after the transition), or None if the
    /// switch would be skipped (variant not present).
    pub fn steady_render(&self, variant: FogVariant) -> Option<FogRender> {
        let p = self.find_preset(variant)?;
        let mut r = self.render;
        Self::apply_instant_to(&mut r, p);
        Some(r)
    }
}

/// `UpdateFogForBiome` mapping: biome + precipitation -> fog variant.
/// Plains: Rain->PlainsRain else Plains. Taiga: Snow->TaigaSnow else Taiga. Sandy->Sandy.
/// None/Frozen/other -> Default (Frozen has a preset but the controller never requests it).
pub fn fog_variant_for(biome: i32, kind: PrecipitationKind) -> FogVariant {
    match biome {
        BIOME_PLAINS => {
            if kind == PrecipitationKind::Rain {
                FogVariant::PlainsRain
            } else {
                FogVariant::Plains
            }
        }
        BIOME_TAIGA => {
            if kind == PrecipitationKind::Snow {
                FogVariant::TaigaSnow
            } else {
                FogVariant::Taiga
            }
        }
        BIOME_SANDY => FogVariant::Sandy,
        _ => FogVariant::Default,
    }
}

// ---------------------------------------------------------------------------------------------
// Particle parameters (plain numbers extracted from the scene's Rain / Snow particle systems)
// ---------------------------------------------------------------------------------------------

/// Renderer billboard mode (`ParticleSystemRenderMode`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParticleRenderMode {
    Billboard,
    VerticalBillboard,
}

/// Numbers needed to reproduce the look of a precipitation particle system
/// (box emitter above the player, constant start values, world-space gravity).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParticleParams {
    /// Particles per second (`rateOverTime`).
    pub emission_rate: f32,
    /// `startLifetime` (s, constant).
    pub start_lifetime: f32,
    /// `startSpeed` (m/s, constant).
    pub start_speed: f32,
    /// `startSize` (m, constant).
    pub start_size: f32,
    /// `gravityModifier` (multiplies 9.81 m/s^2 downward).
    pub gravity_modifier: f32,
    pub max_particles: u32,
    /// Shape: Box (type 5); local `m_Scale` (m) and `m_Position` relative to the prefab root
    /// (root = player + `player_offset`).
    pub box_scale: [f32; 3],
    pub shape_position: [f32; 3],
    /// Shape `sphericalDirectionAmount` and `randomPositionAmount`.
    pub spherical_direction_amount: f32,
    pub random_position_amount: f32,
    /// Collision module: dampen, energy loss, min kill speed, sends collision messages
    /// (rain only; rain splash sub-emitter `RainImpact` is spawned on collision, `type: 1`).
    pub collision_dampen: f32,
    pub collision_bounce: f32,
    pub collision_energy_loss: f32,
    pub collision_min_kill_speed: f32,
    pub has_collision_sub_emitter: bool,
    /// Colour-over-lifetime alpha fade start (0..1 of lifetime; alpha 1 -> 0 until the end),
    /// or None when the module is disabled.
    pub alpha_fade_start: Option<f32>,
    pub render_mode: ParticleRenderMode,
    /// Renderer `m_LengthScale`, `m_MaxParticleSize`.
    pub length_scale: f32,
    pub max_particle_size: f32,
}

impl PrefabId {
    /// Parameters serialized in `NetworkGame.unity` for the `Rain` (particle system 2089127896) and
    /// `Snow` (1843006744) objects. Start speed uses `scalar` (minMaxState 0 = constant).
    pub fn particle_params(self) -> ParticleParams {
        match self {
            PrefabId::Rain => ParticleParams {
                emission_rate: 80.0,
                start_lifetime: 4.0,
                start_speed: 0.0,
                start_size: 0.065,
                gravity_modifier: 2.0,
                max_particles: 1000,
                box_scale: [16.0, 0.0, 16.0],
                shape_position: [0.0, 64.0, 0.0],
                spherical_direction_amount: 0.0,
                random_position_amount: 0.0,
                collision_dampen: 1.0,
                collision_bounce: 0.0,
                collision_energy_loss: 0.0,
                collision_min_kill_speed: 1.0,
                has_collision_sub_emitter: true,
                alpha_fade_start: None,
                render_mode: ParticleRenderMode::VerticalBillboard,
                length_scale: 2.0,
                max_particle_size: 0.5,
            },
            PrefabId::Snow => ParticleParams {
                emission_rate: 120.0,
                start_lifetime: 12.0,
                start_speed: 1.0,
                start_size: 0.08,
                gravity_modifier: 0.15,
                max_particles: 10000,
                box_scale: [16.0, 0.0, 16.0],
                shape_position: [0.0, 0.0, 0.0],
                spherical_direction_amount: 0.39,
                random_position_amount: 1.0,
                collision_dampen: 0.5,
                collision_bounce: 0.0,
                collision_energy_loss: 0.005,
                collision_min_kill_speed: 0.0,
                has_collision_sub_emitter: false,
                alpha_fade_start: Some(55319.0 / 65535.0),
                render_mode: ParticleRenderMode::Billboard,
                length_scale: 2.0,
                max_particle_size: 0.5,
            },
        }
    }
}

// ---------------------------------------------------------------------------------------------
// WeatherController
// ---------------------------------------------------------------------------------------------

/// `WeatherController` state machine. Create with [`WeatherController::new`], feed it the
/// network role / biome / player info and call [`update`](WeatherController::update) per frame.
pub struct WeatherController {
    pub cfg: WeatherConfig,
    pub fog: FogController,
    /// Server-side replicated object (Some on host/dedicated server).
    pub net_server: Option<WeatherNetState>,
    pub role: NetRole,

    /// `isRaining`.
    pub is_raining: bool,
    /// `rainProgressCurrent` -> shader `_WeatherProgress`.
    pub rain_progress_current: f32,
    pub rain_progress_target: f32,
    pub current_kind: PrecipitationKind,
    /// Global shader `_WeatherType` (0/1/2).
    pub shader_weather_type: f32,
    has_loaded_rain_progress: bool,
    check_timer_seconds: f32,
    initialized_from_save: bool,
    last_net_raining: bool,
    last_net_progress: f32,

    /// Loaded save (`SaveManager.TryGetLoadedWeather`).
    pub loaded_weather: Option<WeatherSnapshot>,
    /// A player transform exists (else C# uses origin / BiomeId.None in some paths).
    pub player_present: bool,
    /// `GetBiomeAtPosition(player position)` supplied by the caller (BiomeId as i32).
    pub player_biome: i32,
    active_biome: i32,
    active_root: Option<PrefabId>,
    root_active: bool,
    next_follow_update: f32,
    root_position: [f32; 3],
    events: Vec<WeatherEvent>,
}

impl WeatherController {
    /// `Awake`: progress 0, `_WeatherType` 0.
    pub fn new(cfg: WeatherConfig, fog: FogController, role: NetRole) -> Self {
        let net_server = if role.server_active { Some(WeatherNetState::scene_default()) } else { None };
        WeatherController {
            cfg,
            fog,
            net_server,
            role,
            is_raining: false,
            rain_progress_current: 0.0,
            rain_progress_target: 0.0,
            current_kind: PrecipitationKind::None,
            shader_weather_type: 0.0,
            has_loaded_rain_progress: false,
            check_timer_seconds: 0.0,
            initialized_from_save: false,
            last_net_raining: false,
            last_net_progress: 0.0,
            loaded_weather: None,
            player_present: false,
            player_biome: BIOME_NONE,
            active_biome: BIOME_NONE,
            active_root: None,
            root_active: false,
            next_follow_update: 0.0,
            root_position: [0.0; 3],
            events: Vec::new(),
        }
    }

    /// Scene configuration (offline).
    pub fn scene_default(role: NetRole) -> Self {
        Self::new(WeatherConfig::scene_default(), FogController::scene_default(), role)
    }

    pub fn take_events(&mut self) -> Vec<WeatherEvent> {
        std::mem::take(&mut self.events)
    }
    pub fn is_initialized(&self) -> bool {
        self.initialized_from_save
    }
    /// `_WeatherProgress` shader float.
    pub fn shader_weather_progress(&self) -> f32 {
        self.rain_progress_current
    }
    /// Active precipitation prefab (None when disabled or absent) and its world position
    /// (player + offset, updated every `followUpdateRate`).
    pub fn active_precipitation(&self) -> Option<(PrefabId, [f32; 3])> {
        if self.root_active {
            self.active_root.map(|p| (p, self.root_position))
        } else {
            None
        }
    }

    // --- helpers ---------------------------------------------------------------------------

    fn get_prefab_for_biome(&self, biome: i32) -> Option<PrefabId> {
        self.cfg.biome_weather.iter().find(|e| e.biome == biome).and_then(|e| e.prefab)
    }
    fn get_kind_for_biome(&self, biome: i32) -> PrecipitationKind {
        self.cfg.biome_weather.iter().find(|e| e.biome == biome).map(|e| e.kind).unwrap_or(PrecipitationKind::None)
    }
    fn save_snapshot(&mut self) {
        self.events.push(WeatherEvent::SaveSnapshot(WeatherSnapshot { is_raining: self.is_raining, rain_progress: self.rain_progress_current }));
    }
    fn sync_net_state_from_server(&mut self, include_progress: bool) {
        if !self.cfg.use_network_state_in_multiplayer || !self.role.server_active {
            return;
        }
        let (is_raining, cur) = (self.is_raining, self.rain_progress_current);
        if let Some(net) = self.net_server.as_mut() {
            if net.is_raining != is_raining {
                net.server_set_raining(is_raining);
            }
            if include_progress {
                net.server_set_progress_instant(cur);
            }
        }
    }

    fn update_fog_for_biome(&mut self, biome: i32, kind: PrecipitationKind) {
        let variant = fog_variant_for(biome, kind);
        if self.fog.current_variant == variant {
            return;
        }
        self.fog.switch_preset(variant);
    }

    fn set_precipitation_kind(&mut self, new_kind: PrecipitationKind) {
        if new_kind == self.current_kind && !self.has_loaded_rain_progress {
            return;
        }
        let old = self.current_kind;
        self.current_kind = new_kind;
        match new_kind {
            PrecipitationKind::None => {
                self.shader_weather_type = 0.0;
                self.rain_progress_target = 0.0;
                if old == PrecipitationKind::Rain {
                    self.events.push(WeatherEvent::RemoveMusicTag(WeatherMusicTag::Rain));
                } else if old == PrecipitationKind::Snow {
                    self.events.push(WeatherEvent::RemoveMusicTag(WeatherMusicTag::Snow));
                }
                self.events.push(WeatherEvent::StopRainLoop);
            }
            PrecipitationKind::Rain => {
                self.shader_weather_type = 1.0;
                self.rain_progress_target = 1.0;
                if !self.has_loaded_rain_progress {
                    self.rain_progress_current = 0.0;
                }
                self.events.push(WeatherEvent::SuggestMusicTag(WeatherMusicTag::Rain));
                self.events.push(WeatherEvent::PlayRainLoop);
            }
            PrecipitationKind::Snow => {
                self.shader_weather_type = 2.0;
                self.rain_progress_target = 1.0;
                if !self.has_loaded_rain_progress {
                    self.rain_progress_current = 0.0;
                }
                self.events.push(WeatherEvent::SuggestMusicTag(WeatherMusicTag::Snow));
                self.events.push(WeatherEvent::StopRainLoop);
            }
        }
        self.has_loaded_rain_progress = false;
        self.rain_progress_current = clamp01(self.rain_progress_current);
    }

    /// `ApplyVisualsBiomeAware` using `self.player_biome`.
    pub fn apply_visuals_biome_aware(&mut self) {
        let biome = self.player_biome;
        if !self.is_raining {
            self.root_active = false;
            self.set_precipitation_kind(PrecipitationKind::None);
            self.update_fog_for_biome(biome, PrecipitationKind::None);
            self.active_biome = biome;
            return;
        }

        let kind_for_biome = self.get_kind_for_biome(biome);

        if self.active_root.is_some() && biome == self.active_biome {
            self.root_active = true;
            self.set_precipitation_kind(kind_for_biome);
            self.update_fog_for_biome(biome, kind_for_biome);
            return;
        }

        self.root_active = false;
        self.active_biome = biome;

        let root = self.get_prefab_for_biome(biome);
        if root.is_none() {
            self.active_root = None;
            self.set_precipitation_kind(PrecipitationKind::None);
            self.update_fog_for_biome(biome, PrecipitationKind::None);
            return;
        }

        self.active_root = root;
        self.root_active = true;

        self.set_precipitation_kind(kind_for_biome);
        self.update_fog_for_biome(biome, kind_for_biome);

        self.next_follow_update = 0.0;
        // UpdateWeatherFollow(0): position only if a player transform exists; the caller drives
        // positions through `update_weather_follow` (needs the player position).
    }

    /// `UpdateWeatherFollow(dt)`: every `followUpdateRate` s sets the root to player + offset.
    pub fn update_weather_follow(&mut self, dt: f32, player_pos: [f32; 3]) {
        if self.active_root.is_none() || !self.player_present {
            return;
        }
        self.next_follow_update -= dt;
        if self.next_follow_update > 0.0 {
            return;
        }
        self.next_follow_update = self.cfg.follow_update_rate;
        let o = self.cfg.player_offset;
        self.root_position = [player_pos[0] + o[0], player_pos[1] + o[1], player_pos[2] + o[2]];
    }

    fn set_rain_internal(&mut self, value: bool, from_load: bool) {
        if self.is_raining == value && self.initialized_from_save {
            return;
        }
        self.is_raining = value;
        self.sync_net_state_from_server(false);

        if !self.is_raining && from_load {
            self.rain_progress_current = 0.0;
            self.rain_progress_target = 0.0;
            self.shader_weather_type = 0.0;
            self.root_active = false;
            self.set_precipitation_kind(PrecipitationKind::None);
            let biome = if self.player_present { self.player_biome } else { BIOME_NONE };
            self.update_fog_for_biome(biome, PrecipitationKind::None);
        } else {
            self.apply_visuals_biome_aware();
        }

        self.events.push(WeatherEvent::WeatherChanged(self.is_raining));
        if !from_load {
            self.save_snapshot();
        }
    }

    /// `InitializeFromSaveOrDefault` (call once the world is ready, or on scene load for clients).
    pub fn initialize_from_save_or_default(&mut self) {
        if self.initialized_from_save {
            return;
        }
        self.initialized_from_save = true;

        if self.cfg.use_network_state_in_multiplayer && self.role.is_pure_client() {
            self.is_raining = false;
            self.has_loaded_rain_progress = false;
            self.rain_progress_current = 0.0;
            self.rain_progress_target = 0.0;
            self.shader_weather_type = 0.0;
            self.set_precipitation_kind(PrecipitationKind::None);
            return;
        }

        let mut target_state = self.cfg.start_raining_on_new_world;
        self.has_loaded_rain_progress = false;

        if let Some(snap) = self.loaded_weather {
            target_state = snap.is_raining;
            self.rain_progress_current = clamp01(snap.rain_progress);
            self.has_loaded_rain_progress = true;
        } else {
            self.rain_progress_current = 0.0;
            self.shader_weather_type = 0.0;
        }

        self.rain_progress_target = if target_state { 1.0 } else { 0.0 };
        self.set_rain_internal(target_state, true);
        self.sync_net_state_from_server(true);
        self.save_snapshot();
    }

    /// `SetRain(bool)` (chat command / external).
    pub fn set_rain(&mut self, value: bool) {
        if self.cfg.use_network_state_in_multiplayer && self.role.server_active {
            if let Some(net) = self.net_server.as_mut() {
                net.server_set_raining(value);
            }
        }
        if !self.role.client_active || self.role.server_active {
            self.set_rain_internal(value, false);
        }
    }

    /// `OnChunkChanged` / player relocation: biome under the player changed.
    pub fn on_chunk_changed(&mut self, biome: i32) {
        self.player_biome = biome;
        self.apply_visuals_biome_aware();
    }

    /// `OnNetRainingChanged` (client hook).
    pub fn on_net_raining_changed(&mut self, value: bool) {
        self.set_rain_internal(value, true);
        self.apply_visuals_biome_aware();
    }
    /// `OnNetProgressChanged` (client hook).
    pub fn on_net_progress_changed(&mut self, p01: f32) {
        self.rain_progress_current = clamp01(p01);
        if self.rain_progress_current <= 0.0001 {
            self.shader_weather_type = 0.0;
        }
    }

    fn update_rain_progress(&mut self, dt: f32) {
        if self.cfg.rain_progress_speed <= 0.0 {
            return;
        }
        if approximately(self.rain_progress_current, self.rain_progress_target) {
            return;
        }
        let prev = self.rain_progress_current;
        self.rain_progress_current = move_towards(self.rain_progress_current, self.rain_progress_target, self.cfg.rain_progress_speed * dt);
        self.rain_progress_current = clamp01(self.rain_progress_current);
        if !approximately(prev, self.rain_progress_current) {
            if self.rain_progress_target == 0.0 && self.rain_progress_current.abs() < 0.0001 {
                self.shader_weather_type = 0.0;
            }
            self.save_snapshot();
        }
    }

    fn evaluate_random_toggle(&mut self, roll: &mut dyn FnMut() -> f32) {
        if self.cfg.enable_chance <= 0.0 && self.cfg.disable_chance <= 0.0 {
            return;
        }
        let r = roll();
        if !self.is_raining {
            if self.cfg.enable_chance > 0.0 && r <= self.cfg.enable_chance {
                self.set_rain_internal(true, false);
            }
        } else if self.cfg.disable_chance > 0.0 && r <= self.cfg.disable_chance {
            self.set_rain_internal(false, false);
        }
    }

    /// Server-side `WeatherNetState.Update` (unscaled dt). No-op if there is no server state.
    pub fn update_net_server(&mut self, unscaled_dt: f32) {
        if let Some(n) = self.net_server.as_mut() {
            n.update_server(unscaled_dt);
        }
    }

    /// `Update()`.
    /// * `delta_time` / `unscaled_delta_time`: `Time.deltaTime` / `Time.unscaledDeltaTime`.
    /// * `net`: replicated state for pure clients (None if not yet spawned).
    /// * `player_pos`: for the precipitation follow.
    /// * `roll`: `UnityEngine.Random.value` in [0,1]; invoked only when Unity would.
    pub fn update(&mut self, delta_time: f32, unscaled_delta_time: f32, net: Option<NetView>, player_pos: [f32; 3], roll: &mut dyn FnMut() -> f32) {
        self.fog.update(delta_time);
        if !self.initialized_from_save {
            return;
        }
        let dt = if self.cfg.use_unscaled_time { unscaled_delta_time } else { delta_time };

        if self.cfg.use_network_state_in_multiplayer && self.role.is_pure_client() {
            if let Some(n) = net {
                if n.is_raining != self.last_net_raining {
                    self.last_net_raining = n.is_raining;
                    self.set_rain_internal(n.is_raining, true);
                }
                if !approximately(n.rain_progress01, self.last_net_progress) {
                    self.last_net_progress = n.rain_progress01;
                    self.rain_progress_current = clamp01(n.rain_progress01);
                    if self.rain_progress_current <= 0.0001 {
                        self.shader_weather_type = 0.0;
                    }
                }
            }
            if self.is_raining {
                self.update_weather_follow(dt, player_pos);
            }
            return;
        }

        if self.is_raining {
            self.update_weather_follow(dt, player_pos);
        }
        self.update_rain_progress(dt);

        if !self.cfg.auto_toggle_enabled {
            return;
        }
        if self.cfg.check_period_minutes <= 0.0 {
            return;
        }
        let period_sec = f32::max(1.0, self.cfg.check_period_minutes * 60.0);
        self.check_timer_seconds += dt;
        if self.check_timer_seconds < period_sec {
            return;
        }
        self.check_timer_seconds -= period_sec;
        self.evaluate_random_toggle(roll);
    }

    /// `ForceClearShaderWeather` (non-gameplay scene / scene unload).
    pub fn force_clear_shader_weather(&mut self) {
        self.has_loaded_rain_progress = false;
        self.rain_progress_current = 0.0;
        self.rain_progress_target = 0.0;
        self.shader_weather_type = 0.0;
        self.root_active = false;
        self.current_kind = PrecipitationKind::None;
        self.set_precipitation_kind(PrecipitationKind::None);
        self.shader_weather_type = 0.0;
    }

    /// `HardResetWeatherState`.
    pub fn hard_reset(&mut self) {
        self.is_raining = false;
        self.check_timer_seconds = 0.0;
        self.initialized_from_save = false;
        self.has_loaded_rain_progress = false;
        self.rain_progress_current = 0.0;
        self.rain_progress_target = 0.0;
        self.shader_weather_type = 0.0;
        self.set_precipitation_kind(PrecipitationKind::None);
        self.root_active = false;
        self.active_root = None;
        self.active_biome = BIOME_NONE;
        self.player_present = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn no_roll() -> impl FnMut() -> f32 {
        || panic!("roll must not be consumed")
    }

    #[test]
    fn scene_config_values() {
        let c = WeatherConfig::scene_default();
        assert_eq!(c.rain_progress_speed, 0.01);
        assert_eq!(c.check_period_minutes, 5.0);
        assert_eq!(c.enable_chance, 0.1);
        assert_eq!(c.disable_chance, 0.3);
        assert_eq!(c.player_offset, [0.0, 30.0, 0.0]);
        assert_eq!(c.biome_weather.len(), 5);
        assert_eq!(c.biome_weather[3].kind, PrecipitationKind::Snow);
        assert_eq!(c.biome_weather[2].prefab, None);
        assert_eq!(WeatherNetState::scene_default().progress_speed, 0.5);
    }

    #[test]
    fn fog_presets_and_quirks() {
        let f = FogController::scene_default();
        assert_eq!(f.presets.len(), 7);
        assert_eq!(f.current_variant, FogVariant::Default);
        assert_eq!(f.render.density, 0.0025);
        assert_eq!(f.render.mode, FogMode::ExponentialSquared);
        // find-first quirk: PlainsRain is the 0.01 preset, TaigaSnow missing
        assert_eq!(f.find_preset(FogVariant::PlainsRain).unwrap().density, 0.01);
        assert!(f.find_preset(FogVariant::TaigaSnow).is_none());
        assert_eq!(f.find_preset(FogVariant::Taiga).unwrap().color, [0.8254717, 1.0, 0.91538024, 1.0]);
        assert_eq!(fog_variant_for(BIOME_FROZEN, PrecipitationKind::Snow), FogVariant::Default);
        assert_eq!(fog_variant_for(BIOME_PLAINS, PrecipitationKind::Rain), FogVariant::PlainsRain);
        assert_eq!(fog_variant_for(BIOME_SANDY, PrecipitationKind::None), FogVariant::Sandy);
        // Exp2 fog amount: d=0.0025, z=400 -> x=1 -> 1 - e^-1
        let r = f.render;
        assert!((r.fog_amount(400.0) - (1.0 - (-1.0f32).exp())).abs() < 1e-5);
    }

    #[test]
    fn fog_transition_20s() {
        let mut f = FogController::scene_default();
        assert!(f.switch_preset(FogVariant::Taiga));
        assert_eq!(f.current_variant, FogVariant::Taiga);
        assert!(f.is_transitioning());
        // after 10 s: halfway
        for _ in 0..10 {
            f.update(1.0);
        }
        // time advances after applying: render reflects t=9/20 after 10 updates (first step at switch used dt 0)
        let d = f.render.density;
        assert!(d > 0.0025 && d < 0.008, "{d}");
        for _ in 0..40 {
            f.update(1.0);
        }
        assert!(!f.is_transitioning());
        assert_eq!(f.render.density, 0.008);
        assert_eq!(f.render.color, [0.8254717, 1.0, 0.91538024, 1.0]);
        // missing preset: no change
        assert!(!f.switch_preset(FogVariant::TaigaSnow));
        assert_eq!(f.current_variant, FogVariant::Taiga);
        // instant
        f.switch_preset_with(FogVariant::Sandy, 0.0);
        assert_eq!(f.render.density, 0.005);
    }

    #[test]
    fn net_state_ramp() {
        let mut n = WeatherNetState::scene_default();
        n.server_set_raining(true);
        n.update_server(1.0);
        assert_eq!(n.rain_progress01, 0.5);
        n.update_server(1.0);
        assert_eq!(n.rain_progress01, 1.0);
        n.update_server(1.0);
        assert_eq!(n.rain_progress01, 1.0);
        n.server_set_raining(false);
        n.update_server(0.5);
        assert_eq!(n.rain_progress01, 0.75);
    }

    #[test]
    fn rain_toggle_and_progress_ramp() {
        let mut w = WeatherController::scene_default(NetRole::OFFLINE);
        w.player_present = true;
        w.player_biome = BIOME_PLAINS;
        w.initialize_from_save_or_default();
        assert!(!w.is_raining);
        assert_eq!(w.shader_weather_type, 0.0);
        // not due yet: no roll consumed
        w.update(1.0, 1.0, None, [0.0; 3], &mut no_roll());
        // jump to the 5 minute mark; a roll of 0.05 <= 0.1 enables rain
        let mut r = || 0.05f32;
        w.update(299.0, 299.0, None, [0.0; 3], &mut r);
        assert!(w.is_raining);
        assert_eq!(w.current_kind, PrecipitationKind::Rain);
        assert_eq!(w.shader_weather_type, 1.0);
        assert_eq!(w.rain_progress_target, 1.0);
        assert_eq!(w.fog.current_variant, FogVariant::PlainsRain);
        assert_eq!(w.active_precipitation().map(|p| p.0), Some(PrefabId::Rain));
        let ev = w.take_events();
        assert!(ev.contains(&WeatherEvent::PlayRainLoop));
        assert!(ev.contains(&WeatherEvent::SuggestMusicTag(WeatherMusicTag::Rain)));
        assert!(ev.contains(&WeatherEvent::WeatherChanged(true)));
        // ramp 0.01 / s: after 10 s progress = 0.1 (+/- the 299 s step already ramped 1.0 -> clamp)
        // the 299 s step ran update_rain_progress before the toggle (target still 0), so progress is 0.
        let p0 = w.rain_progress_current;
        assert_eq!(p0, 0.0);
        w.update(10.0, 10.0, None, [0.0; 3], &mut no_roll());
        assert!((w.rain_progress_current - 0.1).abs() < 1e-6);
        // disable roll after 5 more minutes: roll 0.5 > 0.3 keeps raining
        let mut r2 = || 0.5f32;
        w.update(290.0, 290.0, None, [0.0; 3], &mut r2);
        assert!(w.is_raining);
        // next period roll 0.3 <= 0.3 stops rain (progress ramps down afterwards)
        let mut r3 = || 0.3f32;
        w.update(300.0, 300.0, None, [0.0; 3], &mut r3);
        assert!(!w.is_raining);
        assert_eq!(w.current_kind, PrecipitationKind::None);
        assert_eq!(w.rain_progress_target, 0.0);
    }

    #[test]
    fn biome_rules() {
        let mut w = WeatherController::scene_default(NetRole::OFFLINE);
        w.player_present = true;
        w.player_biome = BIOME_TAIGA;
        w.initialize_from_save_or_default();
        w.set_rain(true);
        assert_eq!(w.current_kind, PrecipitationKind::Snow);
        assert_eq!(w.shader_weather_type, 2.0);
        assert_eq!(w.active_precipitation().map(|p| p.0), Some(PrefabId::Snow));
        // TaigaSnow preset is not resolvable (scene quirk) -> fog stays Default (from start)
        assert_eq!(w.fog.current_variant, FogVariant::Default);
        // walk into Sandy: no prefab -> kind None
        w.on_chunk_changed(BIOME_SANDY);
        assert_eq!(w.current_kind, PrecipitationKind::None);
        assert_eq!(w.shader_weather_type, 0.0);
        assert!(w.active_precipitation().is_none());
        assert_eq!(w.fog.current_variant, FogVariant::Sandy);
        // back to plains while raining: rain
        w.on_chunk_changed(BIOME_PLAINS);
        assert_eq!(w.current_kind, PrecipitationKind::Rain);
        assert_eq!(w.rain_progress_target, 1.0);
    }

    #[test]
    fn follow_and_clients() {
        let mut w = WeatherController::scene_default(NetRole::OFFLINE);
        w.player_present = true;
        w.player_biome = BIOME_PLAINS;
        w.initialize_from_save_or_default();
        w.set_rain(true);
        w.update(0.016, 0.016, None, [10.0, 5.0, -3.0], &mut no_roll());
        assert_eq!(w.active_precipitation().unwrap().1, [10.0, 35.0, -3.0]);
        // pure client mirrors the net values
        let mut c = WeatherController::scene_default(NetRole::CLIENT);
        c.player_present = true;
        c.player_biome = BIOME_PLAINS;
        c.initialize_from_save_or_default();
        c.update(0.016, 0.016, Some(NetView { is_raining: true, rain_progress01: 0.4 }), [0.0; 3], &mut no_roll());
        assert!(c.is_raining);
        assert_eq!(c.rain_progress_current, 0.4);
        c.update(0.016, 0.016, Some(NetView { is_raining: false, rain_progress01: 0.0 }), [0.0; 3], &mut no_roll());
        assert!(!c.is_raining);
        assert_eq!(c.shader_weather_type, 0.0);
    }

    #[test]
    fn load_snapshot_restores_progress() {
        let mut w = WeatherController::scene_default(NetRole::HOST);
        w.loaded_weather = Some(WeatherSnapshot { is_raining: true, rain_progress: 0.7 });
        w.player_present = true;
        w.player_biome = BIOME_PLAINS;
        w.initialize_from_save_or_default();
        assert!(w.is_raining);
        assert_eq!(w.rain_progress_current, 0.7);
        let net = w.net_server.as_ref().unwrap();
        assert!(net.is_raining);
        assert_eq!(net.rain_progress01, 0.7);
    }

    #[test]
    fn particle_numbers() {
        let r = PrefabId::Rain.particle_params();
        assert_eq!((r.emission_rate, r.start_lifetime, r.gravity_modifier, r.start_size), (80.0, 4.0, 2.0, 0.065));
        let s = PrefabId::Snow.particle_params();
        assert_eq!((s.emission_rate, s.start_lifetime, s.gravity_modifier, s.start_size), (120.0, 12.0, 0.15, 0.08));
        assert_eq!(s.box_scale, [16.0, 0.0, 16.0]);
    }
}
