//! Player survival / movement-rule logic (pure port of the survival parts of `PlayerController.cs`).
//!
//! Numbers come from the serialized `PlayerNetworkPrefab.prefab` (dumped in `ref/player.txt`), NOT from the C#
//! field initializers: e.g. HP 25, hunger 16, moveSpeed 3.5, flightHorizontalDampen 3, regenerate timings.
//!
//! The C# uses coroutines (`AutoRegenerate`, `HungerTick`, `Starvation`, `FreezingTick`, `ThawTick`,
//! `FreezingDamageTick`). They are modelled here as explicit timers advanced by
//! [`PlayerSurvival::update`], each loop body is a port of one coroutine iteration and the `yield return
//! wait` delay is the next due time. `UnityEngine.Random` is replaced by the [`Rng01`] trait.
//!
//! Skipped: UI/shaders/sfx, camera, inventory, networking (Commands/TargetRpcs collapse into direct calls:
//! the logic always behaves like the authoritative host / singleplayer), physics queries (grounding, crouch
//! support rays are exposed as inputs / callbacks).

use crate::interact::ToolType;

// ---------------------------------------------------------------------------------------------
// Basic enums
// ---------------------------------------------------------------------------------------------

/// `PlayerController.PlayerState`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerState {
    None,
    Game,
    FullInventory,
    Chat,
    Pause,
    Dead,
    StructureUi,
}

/// `PlayerController.GameMode`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum GameMode {
    Survival = 0,
    Creative = 1,
    Spectator = 2,
}

/// `HungerSource` (debug label of a queued hunger point).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum HungerSource {
    Idle = 0,
    Walk = 1,
    Run = 2,
    Jump = 3,
    Regeneration = 4,
    Overflow = 255,
}

/// Replacement for `UnityEngine.Random`.
pub trait Rng01 {
    /// `Random.value`: uniform in `[0, 1]`.
    fn value(&mut self) -> f32;
    /// `Random.Range(min, max)` for floats.
    fn range(&mut self, min: f32, max: f32) -> f32 {
        let t = self.value();
        min + (max - min) * t
    }
}

/// Small deterministic RNG (SplitMix64) implementing [`Rng01`].
#[derive(Clone, Debug)]
pub struct SplitMixRng(pub u64);

impl Rng01 for SplitMixRng {
    fn value(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9E3779B97F4A7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        z ^= z >> 31;
        ((z >> 40) as f32) / ((1u64 << 24) as f32 - 1.0)
    }
}

// ---------------------------------------------------------------------------------------------
// Configuration (prefab values)
// ---------------------------------------------------------------------------------------------

/// `walkSpeed` (const in C#).
pub const WALK_SPEED: f32 = 2.5;
/// `runSpeed` (readonly in C#).
pub const RUN_SPEED: f32 = 5.0;

/// Serialized `PlayerController` values from `PlayerNetworkPrefab.prefab`.
#[derive(Clone, Debug)]
pub struct PlayerConfig {
    pub speed_damage_in_survival: f32,
    pub speed_damage_in_creative: f32,
    pub npc_hit_knockback_multiplier: f32,
    pub double_jump_window: f32,
    pub flight_vertical_speed: f32,
    pub flight_horizontal_dampen: f32,
    pub hp: i32,
    pub max_hp: i32,
    pub regenerate_time: f32,
    pub regeneration_attempt_random_min_seconds: f32,
    pub regeneration_attempt_random_max_seconds: f32,
    pub regeneration_scheduler_tick_seconds: f32,
    pub spawn_point: [f32; 3],
    pub hunger: i32,
    pub max_hunger: i32,
    pub hunger_sample_interval_seconds: f32,
    pub hunger_idle_drain_per_second: f32,
    pub hunger_walk_drain_per_second: f32,
    pub hunger_run_drain_multiplier: f32,
    pub hunger_jump_drain: f32,
    pub hunger_apply_interval_min_seconds: f32,
    pub hunger_apply_interval_max_seconds: f32,
    pub hunger_movement_min_planar_speed: f32,
    pub hunger_run_threshold_from_walk_speed: f32,
    pub hunger_candidate_queue_capacity: i32,
    pub starvation_damage_seconds: f32,
    pub hunger_tick_seconds: f32,
    pub hunger_per_tick: i32,
    pub freezing: i32,
    pub max_freezing: i32,
    pub freezing_drain_per_second: f32,
    pub warming_freezing_multiplier: f32,
    pub freezing_tick_seconds: f32,
    pub thaw_per_second: f32,
    pub freezing_damage_seconds: f32,
    pub freezing_damage_per_tick: i32,
    pub block_position: [i32; 3],
    pub auto_jump_enabled: bool,
    pub auto_jump_max_height: f32,
    pub auto_jump_clearance: f32,
    pub auto_jump_forward_distance: f32,
    pub auto_jump_min_forward: f32,
    pub move_speed: f32,
    pub armor_weight_speed_penalty_percent_per_weight: f32,
    pub acceleration: f32,
    pub deceleration: f32,
    pub crouch_speed: f32,
    pub crouch_edge_protection_enabled: bool,
    pub crouch_required_support_rays: i32,
    pub crouch_support_probe_radius_scale: f32,
    pub crouch_support_ray_start_height: f32,
    pub crouch_support_ray_length: f32,
    pub edge_balance_max_vertical_speed: f32,
    pub edge_balance_max_planar_speed: f32,
    pub ground_contact_min_normal_y: f32,
    pub ground_contact_grace_seconds: f32,
    pub treat_frozen_blocks_as_slippery: bool,
    pub slippery_ground_deceleration_multiplier: f32,
    pub structure_ui_auto_close_distance: f32,
    pub jump_force: f32,
    pub ground_check_distance: f32,
    pub jump_timer: f32,
    pub step_interval_walk: f32,
    pub step_interval_run: f32,
    pub min_speed_for_step: f32,
    pub landing_min_vertical_speed: f32,
}

impl Default for PlayerConfig {
    /// Values of `ref/player.txt` (prefab serialization).
    fn default() -> Self {
        Self {
            speed_damage_in_survival: 0.5,
            speed_damage_in_creative: 0.3499999940395355,
            npc_hit_knockback_multiplier: 1.0,
            double_jump_window: 0.25,
            flight_vertical_speed: 3.0,
            flight_horizontal_dampen: 3.0,
            hp: 25,
            max_hp: 25,
            regenerate_time: 1.0,
            regeneration_attempt_random_min_seconds: 2.0,
            regeneration_attempt_random_max_seconds: 6.0,
            regeneration_scheduler_tick_seconds: 0.10000000149011612,
            spawn_point: [0.0, 56.0, 0.0],
            hunger: 16,
            max_hunger: 16,
            hunger_sample_interval_seconds: 0.25,
            hunger_idle_drain_per_second: 0.008333333767950535,
            hunger_walk_drain_per_second: 0.008333333767950535,
            hunger_run_drain_multiplier: 2.0,
            hunger_jump_drain: 0.25,
            hunger_apply_interval_min_seconds: 1.0,
            hunger_apply_interval_max_seconds: 10.0,
            hunger_movement_min_planar_speed: 0.10000000149011612,
            hunger_run_threshold_from_walk_speed: 1.25,
            hunger_candidate_queue_capacity: 128,
            starvation_damage_seconds: 3.0,
            hunger_tick_seconds: 80.0,
            hunger_per_tick: 1,
            freezing: 0,
            max_freezing: 16,
            freezing_drain_per_second: 1.0,
            warming_freezing_multiplier: 0.5,
            freezing_tick_seconds: 0.10000000149011612,
            thaw_per_second: 0.5,
            freezing_damage_seconds: 5.0,
            freezing_damage_per_tick: 2,
            block_position: [2, 49, -40],
            auto_jump_enabled: false,
            auto_jump_max_height: 1.0499999523162842,
            auto_jump_clearance: 0.10000000149011612,
            auto_jump_forward_distance: 0.6000000238418579,
            auto_jump_min_forward: 0.20000000298023225,
            move_speed: 3.5,
            armor_weight_speed_penalty_percent_per_weight: 0.10000000149011612,
            acceleration: 100.0,
            deceleration: 100.0,
            crouch_speed: 1.25,
            crouch_edge_protection_enabled: true,
            crouch_required_support_rays: 3,
            crouch_support_probe_radius_scale: 0.6499999761581421,
            crouch_support_ray_start_height: 0.20000000298023225,
            crouch_support_ray_length: 0.44999998807907107,
            edge_balance_max_vertical_speed: 0.3499999940395355,
            edge_balance_max_planar_speed: 0.20000000298023225,
            ground_contact_min_normal_y: 0.6499999761581421,
            ground_contact_grace_seconds: 0.07999999821186066,
            treat_frozen_blocks_as_slippery: false,
            slippery_ground_deceleration_multiplier: 0.10000000149011612,
            structure_ui_auto_close_distance: 6.5,
            jump_force: 5.0,
            ground_check_distance: 0.10000000149011612,
            jump_timer: 0.20000000298023225,
            step_interval_walk: 0.4000000059604645,
            step_interval_run: 0.3499999940395355,
            min_speed_for_step: 0.20000000298023225,
            landing_min_vertical_speed: 3.5,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Height damage AnimationCurve
// ---------------------------------------------------------------------------------------------

/// One `Keyframe` (weighted mode 0 = classic cubic Hermite with in/out slopes).
#[derive(Clone, Copy, Debug)]
pub struct Keyframe {
    pub time: f32,
    pub value: f32,
    pub in_slope: f32,
    pub out_slope: f32,
}

/// Minimal `AnimationCurve` (clamped pre/post infinity, i.e. serialized `m_PreInfinity = m_PostInfinity = 2`).
#[derive(Clone, Debug)]
pub struct AnimationCurve {
    pub keys: Vec<Keyframe>,
}

impl AnimationCurve {
    /// `heightDamageCurve` serialized in the player prefab.
    pub fn height_damage_default() -> Self {
        Self {
            keys: vec![
                Keyframe { time: 0.0, value: 0.0, in_slope: 0.2800099551677704, out_slope: 0.0 },
                Keyframe { time: 5.0, value: 0.0, in_slope: 0.0, out_slope: 1.0 },
                Keyframe { time: 6.0, value: 1.0, in_slope: 1.0, out_slope: 1.0 },
                Keyframe { time: 10.0, value: 5.0, in_slope: 1.0, out_slope: 0.5 },
                Keyframe { time: 100.0, value: 50.0, in_slope: 0.5, out_slope: 0.0 },
            ],
        }
    }

    /// `AnimationCurve.Evaluate(time)`.
    pub fn evaluate(&self, time: f32) -> f32 {
        let n = self.keys.len();
        if n == 0 {
            return 0.0;
        }
        if n == 1 || time <= self.keys[0].time {
            return self.keys[0].value;
        }
        if time >= self.keys[n - 1].time {
            return self.keys[n - 1].value;
        }
        let mut i = 0;
        while i + 1 < n && time >= self.keys[i + 1].time {
            i += 1;
        }
        let k0 = self.keys[i];
        let k1 = self.keys[i + 1];
        let dx = k1.time - k0.time;
        if dx <= 0.0 {
            return k1.value;
        }
        let t = (time - k0.time) / dx;
        let m0 = k0.out_slope * dx;
        let m1 = k1.in_slope * dx;
        let t2 = t * t;
        let t3 = t2 * t;
        let a = 2.0 * t3 - 3.0 * t2 + 1.0;
        let b = t3 - 2.0 * t2 + t;
        let c = t3 - t2;
        let d = -2.0 * t3 + 3.0 * t2;
        a * k0.value + b * m0 + c * m1 + d * k1.value
    }
}

/// Fall damage for a landing with `last_vertical_velocity` (positive downward speed):
/// `(int)heightDamageCurve.Evaluate(Mathf.Ceil(v * 10f) / 10f)`.
pub fn fall_damage(curve: &AnimationCurve, last_vertical_velocity: f32) -> i32 {
    let velocity = (last_vertical_velocity * 10.0).ceil() / 10.0;
    curve.evaluate(velocity) as i32
}

// ---------------------------------------------------------------------------------------------
// Armor
// ---------------------------------------------------------------------------------------------

/// `inventorySystem.TryGetEquippedArmorStats(out defense, out weight, out durabilityCurrent, out durabilityMax)`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ArmorStats {
    pub defense: i32,
    pub weight: i32,
    pub durability_current: i32,
    pub durability_max: i32,
}

/// `GetArmorMovementSpeedMultiplier`.
pub fn armor_movement_speed_multiplier(armor: Option<ArmorStats>, penalty_percent_per_weight: f32) -> f32 {
    let Some(a) = armor else { return 1.0 };
    let penalty = penalty_percent_per_weight.max(0.0);
    if a.weight <= 0 || penalty <= 0.0 {
        return 1.0;
    }
    let total = a.weight as f32 * penalty;
    (1.0 - (total * 0.01)).clamp(0.0, 1.0)
}

/// `GetHungerArmorMultiplier`: `1 + max(0, weight) * 0.01`.
pub fn hunger_armor_multiplier(armor: Option<ArmorStats>) -> f32 {
    match armor {
        Some(a) => 1.0 + (a.weight.max(0) as f32 * 0.01),
        None => 1.0,
    }
}

/// Damage after armor: `floor(clamp(incoming - incoming * (defense / 100f), 0, incoming))` where defense is
/// the armor defense if its durability is > 0, else 0.
pub fn damage_after_armor(incoming: i32, armor: Option<ArmorStats>) -> i32 {
    let armor_defense = match armor {
        Some(a) => {
            if a.durability_current > 0 {
                a.defense.max(0)
            } else {
                0
            }
        }
        None => 0,
    };
    let inc = incoming as f32;
    let reduced = inc - (inc * (armor_defense as f32 / 100.0));
    reduced.clamp(0.0, inc).floor() as i32
}

// ---------------------------------------------------------------------------------------------
// Survival state machine
// ---------------------------------------------------------------------------------------------

/// External inputs sampled each [`PlayerSurvival::update`].
#[derive(Clone, Copy, Debug)]
pub struct SurvivalInput {
    pub position: [f32; 3],
    pub armor: Option<ArmorStats>,
    /// `HasWarmingActiveItem()` (active hotbar item has `Warming`).
    pub warming_item_active: bool,
}

impl Default for SurvivalInput {
    fn default() -> Self {
        Self { position: [0.0; 3], armor: None, warming_item_active: false }
    }
}

/// Result of a damage application.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct DamageResult {
    /// `ApplyDamageInternal` returned true.
    pub applied: bool,
    /// HP actually removed.
    pub final_damage: i32,
    /// Damage passed to armor durability (`incomingDamage`, 0 when armor is bypassed).
    pub armor_durability_damage: i32,
    pub died: bool,
}

/// Player survival rules.
#[derive(Clone, Debug)]
pub struct PlayerSurvival {
    pub cfg: PlayerConfig,
    pub curve: AnimationCurve,

    pub state: PlayerState,
    pub mode: GameMode,
    pub hp: i32,
    pub max_hp: i32,
    pub hunger: i32,
    pub max_hunger: i32,
    pub freezing: i32,
    pub max_freezing: i32,
    /// `loadingDamageProtection` (true until `NotifyLocalLoadingCompleted`).
    pub loading_damage_protection: bool,
    pub is_in_frozen_biome: bool,
    pub spawn_point: [f32; 3],
    pub has_spawn_point: bool,
    pub last_vertical_velocity: f32,

    // regen
    regen_loop_next: Option<f32>,
    regen_next_attempt_at: f32,
    // hunger runtime
    hunger_loop_next: Option<f32>,
    hunger_next_sample_at: f32,
    hunger_next_apply_at: f32,
    hunger_queue: std::collections::VecDeque<HungerSource>,
    hunger_overflow_debt: i32,
    hunger_idle_acc: f32,
    hunger_walk_acc: f32,
    hunger_run_acc: f32,
    hunger_jump_acc: f32,
    hunger_last_sample_pos: [f32; 3],
    hunger_sample_pos_init: bool,
    hunger_last_sample_time: f32,
    starvation_next: Option<f32>,
    // freezing
    freezing_loop_next: Option<f32>,
    freezing_remainder: f32,
    thaw_loop_next: Option<f32>,
    thaw_remainder: f32,
    freezing_damage_next: Option<f32>,
    heat_remainder: f32,

    now: f32,
    initialized: bool,
}

impl PlayerSurvival {
    /// Fresh player with prefab values. Call [`initialize`](Self::initialize) afterwards.
    pub fn new() -> Self {
        Self::with_config(PlayerConfig::default())
    }

    pub fn with_config(cfg: PlayerConfig) -> Self {
        Self {
            hp: cfg.hp,
            max_hp: cfg.max_hp,
            hunger: cfg.hunger,
            max_hunger: cfg.max_hunger,
            freezing: cfg.freezing,
            max_freezing: cfg.max_freezing,
            spawn_point: cfg.spawn_point,
            curve: AnimationCurve::height_damage_default(),
            cfg,
            state: PlayerState::None,
            mode: GameMode::Survival,
            loading_damage_protection: true,
            is_in_frozen_biome: false,
            has_spawn_point: false,
            last_vertical_velocity: 0.0,
            regen_loop_next: None,
            regen_next_attempt_at: -1.0,
            hunger_loop_next: None,
            hunger_next_sample_at: 0.0,
            hunger_next_apply_at: 0.0,
            hunger_queue: std::collections::VecDeque::new(),
            hunger_overflow_debt: 0,
            hunger_idle_acc: 0.0,
            hunger_walk_acc: 0.0,
            hunger_run_acc: 0.0,
            hunger_jump_acc: 0.0,
            hunger_last_sample_pos: [0.0; 3],
            hunger_sample_pos_init: false,
            hunger_last_sample_time: 0.0,
            starvation_next: None,
            freezing_loop_next: None,
            freezing_remainder: 0.0,
            thaw_loop_next: None,
            thaw_remainder: 0.0,
            freezing_damage_next: None,
            heat_remainder: 0.0,
            now: 0.0,
            initialized: false,
        }
    }

    // ---- accessors -------------------------------------------------------------------------

    pub fn is_dead(&self) -> bool {
        self.state == PlayerState::Dead
    }
    pub fn is_hunger_full(&self) -> bool {
        self.hunger >= self.max_hunger
    }
    pub fn can_receive_heat(&self) -> bool {
        self.state != PlayerState::Dead && self.mode != GameMode::Creative
    }
    /// Pending hunger points in the candidate queue (debug/tests).
    pub fn hunger_queue_len(&self) -> usize {
        self.hunger_queue.len()
    }
    pub fn hunger_overflow_debt(&self) -> i32 {
        self.hunger_overflow_debt
    }
    pub fn is_starvation_running(&self) -> bool {
        self.starvation_next.is_some()
    }
    pub fn is_freezing_damage_running(&self) -> bool {
        self.freezing_damage_next.is_some()
    }
    pub fn is_regen_running(&self) -> bool {
        self.regen_loop_next.is_some()
    }
    pub fn is_hunger_runtime_running(&self) -> bool {
        self.hunger_loop_next.is_some()
    }

    /// `NpcHitKnockbackMultiplier => Mathf.Max(0f, npcHitKnockbackMultiplier)`.
    pub fn npc_hit_knockback_multiplier(&self) -> f32 {
        self.cfg.npc_hit_knockback_multiplier.max(0.0)
    }

    /// `BlockInteraction.SetSpeedDamage` argument for the current mode (applied in Enable/DisableCreative).
    pub fn block_speed_damage_for_mode(&self) -> f32 {
        if self.mode == GameMode::Creative {
            self.cfg.speed_damage_in_creative
        } else {
            self.cfg.speed_damage_in_survival
        }
    }

    // ---- lifecycle -------------------------------------------------------------------------

    /// `Initialize()` (survival related part): state Game, spawn point, apply game mode, start regen, hunger
    /// runtime, freezing systems and starvation sync.
    pub fn initialize(&mut self, now: f32, spawn_position: [f32; 3]) {
        self.now = now;
        self.apply_game_mode(self.mode, now);
        self.state = PlayerState::Game;
        if !self.has_spawn_point {
            self.spawn_point = spawn_position;
            self.has_spawn_point = true;
        }
        self.regen_loop_next = Some(now);
        self.regen_next_attempt_at = -1.0;
        self.start_hunger_runtime_if_needed(true);
        self.update_freezing_systems();
        self.initialized = true;
        self.sync_starvation_state();
    }

    /// `NotifyLocalLoadingCompleted` -> damage protection off.
    pub fn loading_completed(&mut self) {
        self.loading_damage_protection = false;
    }

    /// `SetRespawnPoint` (ignored for non-finite values).
    pub fn set_respawn_point(&mut self, p: [f32; 3]) {
        if !(p[0].is_finite() && p[1].is_finite() && p[2].is_finite()) {
            return;
        }
        self.spawn_point = p;
        self.has_spawn_point = true;
    }

    /// `ResolveRespawnPosition` with the current transform position as fallback.
    pub fn resolve_respawn_position(&mut self, current_position: [f32; 3]) -> [f32; 3] {
        if !self.has_spawn_point || !(self.spawn_point[0].is_finite() && self.spawn_point[1].is_finite() && self.spawn_point[2].is_finite()) {
            self.spawn_point = current_position;
            self.has_spawn_point = true;
        }
        self.spawn_point
    }

    // ---- game mode ------------------------------------------------------------------------

    /// `ApplyGameModeLocal(mode)` (EnableCreative / DisableCreative + freezing refresh).
    pub fn apply_game_mode(&mut self, mode: GameMode, now: f32) {
        self.now = now;
        self.mode = mode;
        if mode == GameMode::Creative {
            self.enable_creative();
        } else {
            self.disable_creative();
        }
        self.update_freezing_systems();
    }

    fn enable_creative(&mut self) {
        self.stop_freezing_damage();
        self.stop_freezing_coroutine();
        self.regen_loop_next = None;
        self.stop_hunger_runtime(true);
        self.sync_starvation_state();
        // isFlying = false handled by MovementState::on_game_mode_changed
    }

    fn disable_creative(&mut self) {
        // (visual refresh skipped), freezing systems updated by the caller
        self.update_freezing_systems();
        if self.state != PlayerState::Dead {
            if self.regen_loop_next.is_none() {
                self.regen_loop_next = Some(self.now);
                self.regen_next_attempt_at = -1.0;
            }
            self.start_hunger_runtime_if_needed(true);
            self.sync_starvation_state();
        }
    }

    // ---- HP / damage ----------------------------------------------------------------------

    /// `SetHP(hp, max)`.
    pub fn set_hp(&mut self, hp: i32, max: i32) {
        self.max_hp = max.max(1);
        self.hp = hp.clamp(0, self.max_hp);
        if self.hp <= 0 {
            self.dead();
        }
    }

    /// `GetDamage(count)` (armor applies and armor durability is damaged by `count`).
    pub fn get_damage(&mut self, count: i32, armor: Option<ArmorStats>) -> DamageResult {
        self.apply_damage_internal(count, false, true, armor)
    }

    /// `GetDamageBypassingArmor(count)`.
    pub fn get_damage_bypassing_armor(&mut self, count: i32) -> DamageResult {
        self.apply_damage_internal(count, true, false, None)
    }

    /// `ApplyDamageInternal`.
    pub fn apply_damage_internal(&mut self, count: i32, bypass_armor: bool, damage_armor_durability: bool, armor: Option<ArmorStats>) -> DamageResult {
        if self.mode == GameMode::Creative {
            return DamageResult::default();
        }
        if self.state == PlayerState::Dead {
            return DamageResult::default();
        }
        if self.loading_damage_protection {
            return DamageResult::default();
        }
        let incoming = count.max(0);
        if incoming <= 0 {
            return DamageResult::default();
        }
        let mut final_damage = incoming;
        if !bypass_armor {
            final_damage = damage_after_armor(incoming, armor);
        }
        self.hp = (self.hp - final_damage).clamp(0, self.max_hp);
        let armor_dmg = if damage_armor_durability { incoming } else { 0 };
        let mut died = false;
        if self.hp <= 0 {
            self.dead();
            died = true;
        }
        DamageResult { applied: true, final_damage, armor_durability_damage: armor_dmg, died }
    }

    /// `TryApplyNpcContactDamageFromServer` (local path): creative / loading protection gate, then `GetDamage`.
    pub fn try_apply_npc_contact_damage(&mut self, count: i32, armor: Option<ArmorStats>) -> bool {
        let count = count.max(0);
        if count <= 0 {
            return false;
        }
        if self.mode == GameMode::Creative {
            return false;
        }
        if self.loading_damage_protection {
            return false;
        }
        self.get_damage(count, armor).applied
    }

    /// `TryApplyNpcFreezingFromServer` (local path).
    pub fn try_apply_npc_freezing(&mut self, count: i32, rng: &mut dyn Rng01) -> bool {
        let count = count.max(0);
        if count <= 0 {
            return false;
        }
        if self.mode == GameMode::Creative || self.state == PlayerState::Dead || self.loading_damage_protection {
            return false;
        }
        self.try_add_freezing_by_chance(count, rng)
    }

    /// `Regeneration(count)`: returns whether HP changed.
    pub fn regeneration(&mut self, count: i32) -> bool {
        let c = count.max(0);
        if c <= 0 {
            return false;
        }
        let previous = self.hp;
        self.hp = (self.hp + c).clamp(0, self.max_hp);
        self.hp != previous
    }

    /// `CheckFallHeight(isGround)` (hooked to `IsGround`, invoked every FixedUpdate).
    ///
    /// `vertical_velocity_y` = `rb.linearVelocity.y`, `position_y` = `transform.position.y`.
    pub fn check_fall_height(&mut self, is_ground: bool, vertical_velocity_y: f32, position_y: f32, armor: Option<ArmorStats>) -> DamageResult {
        if self.state == PlayerState::Dead {
            return DamageResult::default();
        }
        if self.mode == GameMode::Creative {
            return DamageResult::default();
        }
        if self.loading_damage_protection {
            return DamageResult::default();
        }
        if !is_ground {
            self.last_vertical_velocity = if vertical_velocity_y < 0.0 { -vertical_velocity_y } else { 0.0 };
            if position_y < -100.0 {
                self.last_vertical_velocity = 0.0;
                self.dead();
            }
            return DamageResult::default();
        }
        if self.last_vertical_velocity <= 0.0 {
            return DamageResult::default();
        }
        let dmg = fall_damage(&self.curve, self.last_vertical_velocity);
        let r = self.get_damage(dmg, armor);
        self.last_vertical_velocity = 0.0;
        r
    }

    /// `Dead()` (state transition + stopping of all survival loops).
    pub fn dead(&mut self) {
        if self.state == PlayerState::Dead {
            return;
        }
        self.state = PlayerState::Dead;
        self.regen_loop_next = None;
        self.stop_freezing_damage();
        self.stop_hunger_runtime(false);
        self.starvation_next = None;
    }

    /// `FinishRespawn()` survival part.
    pub fn finish_respawn(&mut self, now: f32) {
        self.now = now;
        self.hp = self.max_hp;
        self.state = PlayerState::Game;
        self.regen_loop_next = Some(now);
        self.regen_next_attempt_at = -1.0;
        // SetHungerInternal(maxHunger, maxHunger, resetRuntimeState: true)
        self.set_hunger_internal(self.max_hunger, self.max_hunger, true);
        self.starvation_next = None;
        self.stop_hunger_runtime(false);
        self.start_hunger_runtime_if_needed(false);
        self.sync_starvation_state();

        self.stop_freezing_coroutine();
        self.stop_thaw_coroutine();
        self.stop_freezing_damage();
        self.freezing_remainder = 0.0;
        self.thaw_remainder = 0.0;
        self.freezing = 0;
    }

    // ---- regeneration ---------------------------------------------------------------------

    /// `GetRegenerationAttemptDelaySeconds`.
    pub fn regeneration_attempt_delay_seconds(&self, rng: &mut dyn Rng01) -> f32 {
        let health_ratio = if self.max_hp > 0 { (self.hp as f32 / self.max_hp as f32).clamp(0.0, 1.0) } else { 0.0 };
        let mut random_min = self.cfg.regeneration_attempt_random_min_seconds.max(0.0);
        let mut random_max = self.cfg.regeneration_attempt_random_max_seconds.max(random_min);
        if random_min <= 0.0 && random_max <= 0.0 {
            let legacy = self.cfg.regenerate_time.max(0.01);
            random_min = legacy;
            random_max = legacy;
        }
        let random_seconds = rng.range(random_min, random_max);
        (health_ratio * random_seconds).max(0.01)
    }

    /// `GetRegenerationChance01`: `hunger / maxHunger`.
    pub fn regeneration_chance01(&self) -> f32 {
        if self.max_hunger <= 0 {
            return 0.0;
        }
        (self.hunger as f32 / self.max_hunger as f32).clamp(0.0, 1.0)
    }

    /// `GetRegenerationHungerQueueChance01`: `1 - hp/maxHP`.
    pub fn regeneration_hunger_queue_chance01(&self) -> f32 {
        if self.max_hp <= 0 {
            return 0.0;
        }
        let ratio = (self.hp as f32 / self.max_hp as f32).clamp(0.0, 1.0);
        1.0 - ratio
    }

    /// `TryRegenerationAttempt`. Returns whether HP was regenerated.
    pub fn try_regeneration_attempt(&mut self, rng: &mut dyn Rng01) -> bool {
        let chance = self.regeneration_chance01();
        let success = chance > 0.0 && rng.value() <= chance;
        let mut regenerated = false;
        if success && self.regeneration(1) {
            regenerated = true;
            // TryQueueHungerDrainFromSuccessfulRegeneration
            let queue_chance = self.regeneration_hunger_queue_chance01();
            let enqueue = queue_chance > 0.0 && rng.value() <= queue_chance;
            if enqueue && self.mode != GameMode::Creative && self.state != PlayerState::Dead && !self.try_enqueue_hunger_candidate(HungerSource::Regeneration) {
                self.hunger_overflow_debt += 1;
            }
        }
        regenerated
    }

    fn regen_step(&mut self, rng: &mut dyn Rng01) {
        let wait = self.cfg.regeneration_scheduler_tick_seconds.max(0.01);
        if self.state == PlayerState::Dead {
            self.regen_loop_next = None;
            return;
        }
        if self.mode == GameMode::Creative || self.hp >= self.max_hp {
            self.regen_next_attempt_at = -1.0;
            self.regen_loop_next = Some(self.now + wait);
            return;
        }
        let now = self.now;
        if self.regen_next_attempt_at < 0.0 {
            self.regen_next_attempt_at = now + self.regeneration_attempt_delay_seconds(rng);
        }
        if now >= self.regen_next_attempt_at {
            self.try_regeneration_attempt(rng);
            self.regen_next_attempt_at = now + self.regeneration_attempt_delay_seconds(rng);
        }
        self.regen_loop_next = Some(now + wait);
    }

    // ---- hunger ---------------------------------------------------------------------------

    /// `SetHunger(value, max)` / `SetHungerInternal(.., resetRuntimeState: true)`.
    pub fn set_hunger(&mut self, value: i32, max: i32) -> bool {
        self.set_hunger_internal(value, max, true)
    }

    fn set_hunger_internal(&mut self, value: i32, max: i32, reset_runtime_state: bool) -> bool {
        let normalized_max = max.max(1);
        let normalized_hunger = value.max(0);
        let changed = self.max_hunger != normalized_max || self.hunger != normalized_hunger;
        self.max_hunger = normalized_max;
        self.hunger = normalized_hunger;
        if reset_runtime_state {
            self.reset_hunger_runtime_state();
        }
        if changed || reset_runtime_state {
            self.sync_starvation_state();
        }
        changed
    }

    /// `ConsumeEdible(satiety)` / `TryConsumeEdibleInternal`. NOTE: hunger is not clamped to `maxHunger`
    /// (only saturated at `int.MaxValue`).
    pub fn consume_edible(&mut self, satiety: i32) -> bool {
        if self.mode == GameMode::Creative {
            return false;
        }
        if satiety <= 0 || self.state == PlayerState::Dead {
            return false;
        }
        if self.hunger >= self.max_hunger {
            return false;
        }
        let next = self.hunger as i64 + satiety as i64;
        let normalized = if next >= i32::MAX as i64 { i32::MAX } else { next as i32 };
        if normalized == self.hunger {
            return false;
        }
        self.hunger = normalized;
        self.sync_starvation_state();
        true
    }

    /// `BlockInteraction` edible gate: `!IsHungerFull` (the item is consumed by the caller even in creative,
    /// where `ConsumeEdible` is a no-op - faithful quirk).
    pub fn can_start_eating(&self) -> bool {
        !self.is_hunger_full()
    }

    /// `NotifyJumpForHunger` (called by a successful jump).
    pub fn notify_jump_for_hunger(&mut self, armor: Option<ArmorStats>) {
        if self.mode == GameMode::Creative || self.state == PlayerState::Dead {
            return;
        }
        let weighted = self.cfg.hunger_jump_drain.max(0.0) * hunger_armor_multiplier(armor);
        self.accumulate_hunger(HungerSource::Jump, weighted);
    }

    fn start_hunger_runtime_if_needed(&mut self, reset_runtime_state: bool) {
        if self.state == PlayerState::Dead {
            return;
        }
        if reset_runtime_state {
            self.reset_hunger_runtime_state();
        }
        if self.hunger_loop_next.is_none() {
            self.hunger_loop_next = Some(self.now);
            // fresh coroutine: sample/apply timers are (re)initialised on its first iteration
            self.hunger_next_sample_at = f32::NEG_INFINITY;
        }
    }

    fn stop_hunger_runtime(&mut self, clear_runtime_state: bool) {
        self.hunger_loop_next = None;
        if clear_runtime_state {
            self.reset_hunger_runtime_state();
        }
    }

    fn reset_hunger_runtime_state(&mut self) {
        self.hunger_queue.clear();
        self.hunger_overflow_debt = 0;
        self.hunger_idle_acc = 0.0;
        self.hunger_walk_acc = 0.0;
        self.hunger_run_acc = 0.0;
        self.hunger_jump_acc = 0.0;
        self.hunger_last_sample_time = self.now;
        self.hunger_sample_pos_init = false;
    }

    fn queue_capacity(&self) -> usize {
        self.cfg.hunger_candidate_queue_capacity.clamp(8, 512) as usize
    }

    fn try_enqueue_hunger_candidate(&mut self, source: HungerSource) -> bool {
        if self.hunger_queue.len() >= self.queue_capacity() {
            return false;
        }
        self.hunger_queue.push_back(source);
        true
    }

    fn accumulate_hunger(&mut self, source: HungerSource, amount: f32) {
        if amount <= 0.0 {
            return;
        }
        let acc = match source {
            HungerSource::Idle => &mut self.hunger_idle_acc,
            HungerSource::Walk => &mut self.hunger_walk_acc,
            HungerSource::Run => &mut self.hunger_run_acc,
            HungerSource::Jump => &mut self.hunger_jump_acc,
            _ => return,
        };
        *acc += amount;
        let mut flushed = 0;
        while *acc >= 1.0 {
            flushed += 1;
            *acc -= 1.0;
        }
        for _ in 0..flushed {
            if !self.try_enqueue_hunger_candidate(source) {
                self.hunger_overflow_debt += 1;
            }
        }
    }

    /// `TickHungerAccumulators(dt)`.
    pub fn tick_hunger_accumulators(&mut self, dt: f32, position: [f32; 3], armor: Option<ArmorStats>) {
        if dt <= 0.0 {
            return;
        }
        let armor_multiplier = hunger_armor_multiplier(armor);
        let idle_drain = self.cfg.hunger_idle_drain_per_second.max(0.0) * dt * armor_multiplier;
        self.accumulate_hunger(HungerSource::Idle, idle_drain);

        let planar_speed = self.sample_hunger_planar_speed(dt, position);
        if planar_speed < self.cfg.hunger_movement_min_planar_speed.max(0.01) {
            return;
        }
        let walk_speed_with_armor =
            (WALK_SPEED * armor_movement_speed_multiplier(armor, self.cfg.armor_weight_speed_penalty_percent_per_weight)).max(0.01);
        let run_threshold = walk_speed_with_armor * self.cfg.hunger_run_threshold_from_walk_speed.max(1.0);
        let running = planar_speed >= run_threshold;

        let mut movement_drain_per_second = self.cfg.hunger_walk_drain_per_second.max(0.0);
        let mut movement_source = HungerSource::Walk;
        if running {
            movement_drain_per_second *= self.cfg.hunger_run_drain_multiplier.max(1.0);
            movement_source = HungerSource::Run;
        }
        self.accumulate_hunger(movement_source, movement_drain_per_second * dt * armor_multiplier);
    }

    fn sample_hunger_planar_speed(&mut self, dt: f32, current_pos: [f32; 3]) -> f32 {
        if !self.hunger_sample_pos_init {
            self.hunger_sample_pos_init = true;
            self.hunger_last_sample_pos = current_pos;
            return 0.0;
        }
        let dx = current_pos[0] - self.hunger_last_sample_pos[0];
        let dz = current_pos[2] - self.hunger_last_sample_pos[2];
        self.hunger_last_sample_pos = current_pos;
        let mag = (dx * dx + 0.0 * 0.0 + dz * dz).sqrt();
        if dt > 0.0 {
            mag / dt
        } else {
            0.0
        }
    }

    fn random_hunger_apply_interval(&self, rng: &mut dyn Rng01) -> f32 {
        let min = self.cfg.hunger_apply_interval_min_seconds.max(0.01);
        let max = self.cfg.hunger_apply_interval_max_seconds.max(min);
        rng.range(min, max)
    }

    /// `TryApplyQueuedHungerDrainOnce`: dequeue one candidate (or overflow debt) and lower hunger by 1.
    pub fn try_apply_queued_hunger_drain_once(&mut self) -> bool {
        if self.hunger <= 0 {
            return false;
        }
        if self.hunger_queue.pop_front().is_none() {
            if self.hunger_overflow_debt <= 0 {
                return false;
            }
            self.hunger_overflow_debt -= 1;
        }
        let previous = self.hunger;
        self.hunger = (self.hunger - 1).max(0);
        if self.hunger == previous {
            return false;
        }
        self.sync_starvation_state();
        true
    }

    fn hunger_step(&mut self, input: &SurvivalInput, rng: &mut dyn Rng01) {
        if self.state == PlayerState::Dead {
            self.hunger_loop_next = None;
            return;
        }
        let now = self.now;
        if self.hunger_next_sample_at == f32::NEG_INFINITY {
            // coroutine start
            self.hunger_next_sample_at = now;
            self.hunger_next_apply_at = now + self.random_hunger_apply_interval(rng);
            self.hunger_last_sample_time = now;
            self.hunger_sample_pos_init = false;
        }
        if self.mode != GameMode::Creative {
            if now >= self.hunger_next_sample_at {
                let dt = (now - self.hunger_last_sample_time).max(0.01);
                self.hunger_last_sample_time = now;
                self.tick_hunger_accumulators(dt, input.position, input.armor);
                self.hunger_next_sample_at = now + self.cfg.hunger_sample_interval_seconds.max(0.05);
            }
            if now >= self.hunger_next_apply_at {
                self.try_apply_queued_hunger_drain_once();
                self.hunger_next_apply_at = now + self.random_hunger_apply_interval(rng);
            }
        } else {
            self.hunger_last_sample_time = now;
            self.hunger_sample_pos_init = false;
            self.hunger_next_sample_at = now + self.cfg.hunger_sample_interval_seconds.max(0.05);
            self.hunger_next_apply_at = now + self.random_hunger_apply_interval(rng);
        }
        self.hunger_loop_next = Some(now + 0.1);
    }

    // ---- starvation -----------------------------------------------------------------------

    fn should_run_starvation_damage(&self) -> bool {
        self.initialized && self.state != PlayerState::Dead && self.mode != GameMode::Creative && self.hunger <= 0
    }

    fn sync_starvation_state(&mut self) {
        if self.should_run_starvation_damage() {
            if self.starvation_next.is_none() {
                self.starvation_next = Some(self.now);
            }
            return;
        }
        self.starvation_next = None;
    }

    fn starvation_step(&mut self) {
        if self.state != PlayerState::Dead && self.mode != GameMode::Creative && self.hunger == 0 {
            self.get_damage_bypassing_armor(1);
            self.starvation_next = Some(self.now + self.cfg.starvation_damage_seconds.max(0.01));
        } else {
            self.starvation_next = None;
        }
    }

    // ---- freezing -------------------------------------------------------------------------

    /// `SetFreezing(value, max)`.
    pub fn set_freezing(&mut self, value: i32, max: i32) {
        let max = if max <= 0 { self.max_freezing } else { max };
        self.max_freezing = max.max(1);
        self.freezing = value.clamp(0, self.max_freezing);
        if self.state != PlayerState::Dead && self.mode != GameMode::Creative {
            if self.freezing >= self.max_freezing {
                self.start_freezing_damage_if_needed();
            } else {
                self.stop_freezing_damage();
            }
        } else {
            self.stop_freezing_damage();
        }
    }

    /// `HandlePlayerBiomeChanged(biome)`: `isInFrozenBiome = biome == Frozen`.
    pub fn on_biome_changed(&mut self, is_frozen_biome: bool, now: f32) {
        self.now = now;
        self.is_in_frozen_biome = is_frozen_biome;
        self.update_freezing_systems();
    }

    /// `UpdateFreezingSystems`.
    pub fn update_freezing_systems(&mut self) {
        if self.mode == GameMode::Creative || self.state == PlayerState::Dead {
            self.stop_freezing_coroutine();
            self.stop_thaw_coroutine();
            self.stop_freezing_damage();
            return;
        }
        if self.is_in_frozen_biome {
            self.stop_thaw_coroutine();
            if self.freezing_loop_next.is_none() {
                self.freezing_loop_next = Some(self.now);
                self.freezing_remainder = 0.0;
            }
        } else {
            self.stop_freezing_coroutine();
            if self.freezing > 0 {
                if self.thaw_loop_next.is_none() {
                    self.thaw_loop_next = Some(self.now);
                    self.thaw_remainder = 0.0;
                }
            } else {
                self.stop_thaw_coroutine();
            }
        }
    }

    fn stop_freezing_coroutine(&mut self) {
        self.freezing_loop_next = None;
        self.freezing_remainder = 0.0;
    }

    fn stop_thaw_coroutine(&mut self) {
        self.thaw_loop_next = None;
        self.thaw_remainder = 0.0;
    }

    fn start_freezing_damage_if_needed(&mut self) {
        if self.freezing_damage_next.is_some() {
            return;
        }
        if self.state == PlayerState::Dead || self.mode == GameMode::Creative || self.max_freezing <= 0 {
            return;
        }
        if self.freezing >= self.max_freezing {
            self.freezing_damage_next = Some(self.now);
        }
    }

    fn stop_freezing_damage(&mut self) {
        self.freezing_damage_next = None;
    }

    /// `GetFreezingIncreaseChance01`: `freezing / maxFreezing`, or `1 / maxFreezing` when 0.
    pub fn freezing_increase_chance01(&self) -> f32 {
        if self.max_freezing <= 0 {
            return 0.0;
        }
        let mut chance = self.freezing as f32 / self.max_freezing as f32;
        if chance <= 0.0 {
            chance = 1.0 / self.max_freezing as f32;
        }
        chance.clamp(0.0, 1.0)
    }

    /// `TryAddFreezingByChance(attempts)`.
    pub fn try_add_freezing_by_chance(&mut self, attempts: i32, rng: &mut dyn Rng01) -> bool {
        let attempts = attempts.max(0);
        if attempts <= 0 {
            return false;
        }
        if self.mode == GameMode::Creative || self.state == PlayerState::Dead {
            return false;
        }
        if self.freezing >= self.max_freezing {
            return false;
        }
        let mut applied = 0;
        let mut i = 0;
        while i < attempts && self.freezing < self.max_freezing {
            let chance = self.freezing_increase_chance01();
            if chance > 0.0 && rng.value() <= chance {
                self.freezing += 1;
                applied += 1;
            }
            i += 1;
        }
        if applied <= 0 {
            return false;
        }
        if self.freezing >= self.max_freezing {
            self.start_freezing_damage_if_needed();
        } else {
            self.stop_freezing_damage();
        }
        true
    }

    fn freezing_step(&mut self, input: &SurvivalInput, rng: &mut dyn Rng01) {
        if !(self.state != PlayerState::Dead && self.mode != GameMode::Creative && self.is_in_frozen_biome) {
            self.freezing_loop_next = None;
            return;
        }
        let mut drain = self.cfg.freezing_drain_per_second;
        if drain > 0.0 && input.warming_item_active {
            drain *= self.cfg.warming_freezing_multiplier.clamp(0.0, 1.0);
        }
        if self.freezing < self.max_freezing && drain > 0.0 {
            let dt = self.cfg.freezing_tick_seconds.max(0.01);
            self.freezing_remainder += drain * dt;
            let attempts = self.freezing_remainder.floor() as i32;
            if attempts > 0 {
                self.freezing_remainder -= attempts as f32;
                self.try_add_freezing_by_chance(attempts, rng);
            }
        }
        self.freezing_loop_next = Some(self.now + self.cfg.freezing_tick_seconds.max(0.01));
    }

    fn thaw_step(&mut self) {
        if !(self.state != PlayerState::Dead && self.mode != GameMode::Creative && !self.is_in_frozen_biome && self.freezing > 0) {
            self.thaw_loop_next = None;
            self.thaw_remainder = 0.0;
            if self.freezing < self.max_freezing {
                self.stop_freezing_damage();
            }
            return;
        }
        if self.cfg.thaw_per_second > 0.0 {
            let dt = self.cfg.freezing_tick_seconds.max(0.01);
            self.thaw_remainder += self.cfg.thaw_per_second * dt;
            let delta = self.thaw_remainder.floor() as i32;
            if delta > 0 {
                self.thaw_remainder -= delta as f32;
                let prev = self.freezing;
                self.freezing = (self.freezing - delta).max(0);
                if prev >= self.max_freezing && self.freezing < self.max_freezing {
                    self.stop_freezing_damage();
                }
            }
        }
        self.thaw_loop_next = Some(self.now + self.cfg.freezing_tick_seconds.max(0.01));
    }

    fn freezing_damage_step(&mut self) {
        if self.state != PlayerState::Dead && self.mode != GameMode::Creative && self.freezing >= self.max_freezing {
            self.get_damage_bypassing_armor(self.cfg.freezing_damage_per_tick.max(1));
            self.freezing_damage_next = Some(self.now + self.cfg.freezing_damage_seconds.max(0.01));
        } else {
            self.freezing_damage_next = None;
        }
    }

    /// `ApplyHeatAmount(heatAmount)`.
    pub fn apply_heat_amount(&mut self, heat_amount: f32) {
        if !self.can_receive_heat() {
            return;
        }
        if heat_amount <= 0.0 {
            return;
        }
        self.heat_remainder += heat_amount;
        let delta = self.heat_remainder.floor() as i32;
        if delta <= 0 {
            return;
        }
        self.heat_remainder -= delta as f32;
        let prev = self.freezing;
        self.freezing = (self.freezing - delta).max(0);
        if prev >= self.max_freezing && self.freezing < self.max_freezing {
            self.stop_freezing_damage();
        }
    }

    // ---- main update ----------------------------------------------------------------------

    /// Advance all periodic loops up to `now`. Call every frame (or at least every 0.1 s).
    pub fn update(&mut self, now: f32, input: &SurvivalInput, rng: &mut dyn Rng01) {
        self.now = now;
        if let Some(t) = self.regen_loop_next {
            if now >= t {
                self.regen_step(rng);
            }
        }
        if let Some(t) = self.hunger_loop_next {
            if now >= t {
                self.hunger_step(input, rng);
            }
        }
        if let Some(t) = self.starvation_next {
            if now >= t {
                self.starvation_step();
            }
        }
        if let Some(t) = self.freezing_loop_next {
            if now >= t {
                self.freezing_step(input, rng);
            }
        }
        if let Some(t) = self.thaw_loop_next {
            if now >= t {
                self.thaw_step();
            }
        }
        if let Some(t) = self.freezing_damage_next {
            if now >= t {
                self.freezing_damage_step();
            }
        }
    }
}

impl Default for PlayerSurvival {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------------------------
// Movement rules: speed, crouch, jump, double-jump window, flight
// ---------------------------------------------------------------------------------------------

/// Action decided by [`MovementState::on_jump_input`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JumpAction {
    None,
    /// A normal jump was performed (apply an upward impulse of `jumpForce`, notify hunger).
    Jump,
    /// Flight was toggled (`true` = now flying).
    ToggleFlight(bool),
}

/// Movement-related player state (jump timers, crouch, flight).
#[derive(Clone, Debug)]
pub struct MovementState {
    pub move_speed: f32,
    pub crouch_held: bool,
    pub is_crouching: bool,
    pub ascend_held: bool,
    pub descend_held: bool,
    pub is_flying: bool,
    pub shift_held: bool,
    pub ctrl_held: bool,
    pub last_jump_pressed_time: f32,
    pub next_time_for_jump: f32,
    pub last_ground_support_contact_time: f32,
}

impl MovementState {
    pub fn new(cfg: &PlayerConfig) -> Self {
        Self {
            move_speed: cfg.move_speed,
            crouch_held: false,
            is_crouching: false,
            ascend_held: false,
            descend_held: false,
            is_flying: false,
            shift_held: false,
            ctrl_held: false,
            last_jump_pressed_time: 0.0,
            next_time_for_jump: 0.0,
            last_ground_support_contact_time: -999.0,
        }
    }

    /// `WalkRunSwitch(isRun)`: only in `PlayerState.Game`.
    pub fn walk_run_switch(&mut self, is_run: bool, state: PlayerState) {
        if state != PlayerState::Game {
            return;
        }
        self.move_speed = if is_run { RUN_SPEED } else { WALK_SPEED };
    }

    /// `IsShiftFlightDescendActive`.
    pub fn is_shift_flight_descend_active(&self, grounded: bool, mode: GameMode) -> bool {
        self.shift_held && mode == GameMode::Creative && self.is_flying && !grounded
    }

    /// `UpdateDescendHeldState(isGrounded)` (called every FixedUpdate).
    pub fn update_descend_held_state(&mut self, grounded: bool, mode: GameMode) {
        self.descend_held = self.ctrl_held || self.is_shift_flight_descend_active(grounded, mode);
    }

    /// `OnCrouchInput(held)`.
    pub fn on_crouch_input(&mut self, held: bool, grounded: bool, state: PlayerState, mode: GameMode) {
        self.crouch_held = held;
        self.descend_held = self.ctrl_held || self.is_shift_flight_descend_active(grounded, mode);
        self.update_crouch_state(grounded, state, mode);
    }

    /// `UpdateCrouchState(isGrounded)`.
    pub fn update_crouch_state(&mut self, grounded: bool, state: PlayerState, mode: GameMode) {
        let wants_crouch = self.crouch_held || (self.shift_held && grounded);
        let should_crouch =
            wants_crouch && state == PlayerState::Game && mode != GameMode::Spectator && !self.is_shift_flight_descend_active(grounded, mode);
        if self.is_crouching == should_crouch {
            return;
        }
        self.is_crouching = should_crouch;
    }

    /// `GetEffectiveMoveSpeed`.
    pub fn effective_move_speed(&self, cfg: &PlayerConfig, armor: Option<ArmorStats>) -> f32 {
        let mut base = if self.is_crouching { cfg.crouch_speed } else { self.move_speed };
        base *= armor_movement_speed_multiplier(armor, cfg.armor_weight_speed_penalty_percent_per_weight);
        base.max(0.0)
    }

    /// `ShouldApplyCrouchEdgeProtection`.
    pub fn should_apply_crouch_edge_protection(&self, cfg: &PlayerConfig, grounded: bool, state: PlayerState) -> bool {
        cfg.crouch_edge_protection_enabled && self.is_crouching && grounded && !self.is_flying && state == PlayerState::Game
    }

    /// `NormalJump`: returns true if a jump should be performed now.
    pub fn normal_jump(&mut self, cfg: &PlayerConfig, now: f32, grounded: bool, state: PlayerState) -> bool {
        if state != PlayerState::Game {
            return false;
        }
        if now >= self.next_time_for_jump && grounded {
            self.next_time_for_jump = now + cfg.jump_timer;
            return true;
        }
        false
    }

    /// `OnJumpInput(pressed)` (also the creative double-jump flight toggle).
    pub fn on_jump_input(&mut self, cfg: &PlayerConfig, pressed: bool, now: f32, grounded: bool, state: PlayerState, mode: GameMode) -> JumpAction {
        if mode != GameMode::Creative {
            if pressed && self.normal_jump(cfg, now, grounded, state) {
                return JumpAction::Jump;
            }
            return JumpAction::None;
        }
        if pressed {
            self.ascend_held = true;
            if grounded && now >= self.next_time_for_jump {
                let jumped = self.normal_jump(cfg, now, grounded, state);
                self.last_jump_pressed_time = now;
                return if jumped { JumpAction::Jump } else { JumpAction::None };
            }
            if (now - self.last_jump_pressed_time) <= cfg.double_jump_window {
                self.is_flying = !self.is_flying;
                self.last_jump_pressed_time = 0.0;
                return JumpAction::ToggleFlight(self.is_flying);
            }
            self.last_jump_pressed_time = now;
        } else {
            self.ascend_held = false;
        }
        JumpAction::None
    }

    /// `SetFlying(value)`: flight only in creative.
    pub fn set_flying(&mut self, value: bool, mode: GameMode) {
        let v = if mode != GameMode::Creative { false } else { value };
        self.is_flying = v;
    }

    /// Game mode change side effect (`EnableCreative`/`DisableCreative`: `isFlying = false`).
    pub fn on_game_mode_changed(&mut self) {
        self.is_flying = false;
    }

    /// `ApplyDeadLock(true)` input resets.
    pub fn on_dead(&mut self) {
        self.ascend_held = false;
        self.descend_held = false;
        self.crouch_held = false;
    }

    /// Creative flight step in `FixedUpdate`: returns the new velocity and whether flight was disabled because
    /// the player is grounded (`if (isFlying && inGround) DisableFlight()` precedes the velocity update).
    pub fn flight_fixed_update(&mut self, cfg: &PlayerConfig, mode: GameMode, grounded: bool, velocity: [f32; 3]) -> ([f32; 3], bool) {
        if mode != GameMode::Creative {
            return (velocity, false);
        }
        let mut disabled = false;
        if self.is_flying && grounded {
            self.is_flying = false;
            disabled = true;
        }
        if self.is_flying {
            let mut vy = 0.0;
            if self.ascend_held {
                vy += cfg.flight_vertical_speed;
            }
            if self.descend_held {
                vy -= cfg.flight_vertical_speed;
            }
            return ([velocity[0] * cfg.flight_horizontal_dampen, vy, velocity[2] * cfg.flight_horizontal_dampen], disabled);
        }
        (velocity, disabled)
    }

    /// `HasGroundContactSupport`.
    pub fn has_ground_contact_support(&self, cfg: &PlayerConfig, now: f32) -> bool {
        (now - self.last_ground_support_contact_time) <= cfg.ground_contact_grace_seconds.max(0.0)
    }

    /// `OnCollisionStay` ground bookkeeping: `normal.y >= groundContactMinNormalY` on a ground-layer collider.
    pub fn on_collision_stay_ground(&mut self, cfg: &PlayerConfig, normal_y: f32, other_in_ground_layer: bool, now: f32) {
        if normal_y >= cfg.ground_contact_min_normal_y && other_in_ground_layer {
            self.last_ground_support_contact_time = now;
        }
    }
}

/// `Vector3.MoveTowards`.
pub fn vec3_move_towards(current: [f32; 3], target: [f32; 3], max_delta: f32) -> [f32; 3] {
    let dx = target[0] - current[0];
    let dy = target[1] - current[1];
    let dz = target[2] - current[2];
    let sqdist = dx * dx + dy * dy + dz * dz;
    if sqdist == 0.0 || (max_delta >= 0.0 && sqdist <= max_delta * max_delta) {
        return target;
    }
    let dist = sqdist.sqrt();
    [current[0] + dx / dist * max_delta, current[1] + dy / dist * max_delta, current[2] + dz / dist * max_delta]
}

/// Planar velocity update in `ApplyMove`:
/// `accel = |target| > |current| ? acceleration : deceleration` (times `slipperyGroundDecelerationMultiplier` when
/// grounded on ice and not accelerating), then `MoveTowards(current, target, accel * dt)`.
pub fn planar_velocity_step(
    cfg: &PlayerConfig,
    current: [f32; 3],
    target: [f32; 3],
    grounded: bool,
    on_slippery_ground: bool,
    dt: f32,
) -> [f32; 3] {
    let mag = |v: [f32; 3]| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    let mut accel = if mag(target) > mag(current) { cfg.acceleration } else { cfg.deceleration };
    if grounded && on_slippery_ground && mag(target) <= mag(current) {
        accel *= cfg.slippery_ground_deceleration_multiplier.clamp(0.0, 1.0);
    }
    vec3_move_towards(current, target, accel * dt)
}

/// `IsSlipperyGroundBlock`.
pub fn is_slippery_ground_block(block: u8, treat_frozen_blocks_as_slippery: bool) -> bool {
    use crate::blocks as b;
    if block == b::BUBBLE_ICE {
        return true;
    }
    if !treat_frozen_blocks_as_slippery {
        return false;
    }
    block == b::FROZEN_DIRT || block == b::FROZEN_STONE || block == b::FROZEN_GRASS
}

/// Crouch edge protection helper: the 5 probe offsets (`CrouchSupportOffsets`: zero, right, left, up, down).
pub const CROUCH_SUPPORT_OFFSETS: [[f32; 2]; 5] = [[0.0, 0.0], [1.0, 0.0], [-1.0, 0.0], [0.0, 1.0], [0.0, -1.0]];

/// Ray origins of `HasCrouchSupportAtCandidate` for the caller to raycast down `max_ray_distance`
/// (accept hits with surface angle <= 45 degrees). `probe_center` = (bounds.center.x + dx, bounds.min.y + dy,
/// bounds.center.z + dz). Returns `(origins, required_hits, max_ray_distance)`.
pub fn crouch_support_rays(cfg: &PlayerConfig, probe_center: [f32; 3], collider_radius_scaled: f32) -> (Vec<[f32; 3]>, i32, f32) {
    let probe_radius = (collider_radius_scaled * cfg.crouch_support_probe_radius_scale).max(0.05);
    let required = cfg.crouch_required_support_rays.clamp(1, CROUCH_SUPPORT_OFFSETS.len() as i32);
    let max_dist = cfg.crouch_support_ray_start_height + cfg.crouch_support_ray_length;
    let origins = CROUCH_SUPPORT_OFFSETS
        .iter()
        .map(|o| [probe_center[0] + o[0] * probe_radius, probe_center[1] + cfg.crouch_support_ray_start_height, probe_center[2] + o[1] * probe_radius])
        .collect();
    (origins, required, max_dist)
}

/// `ConstrainCrouchPlanarVelocity` with a support callback `has_support(candidate_delta)` (delta from the
/// current rigidbody position).
pub fn constrain_crouch_planar_velocity(planar_velocity: [f32; 3], dt: f32, has_support: &mut dyn FnMut([f32; 3]) -> bool) -> [f32; 3] {
    if dt <= 0.0 {
        return planar_velocity;
    }
    let pv = [planar_velocity[0], 0.0, planar_velocity[2]];
    if pv[0] * pv[0] + pv[1] * pv[1] + pv[2] * pv[2] <= 0.000001 {
        return [0.0, 0.0, 0.0];
    }
    let full_step = [pv[0] * dt, pv[1] * dt, pv[2] * dt];
    if has_support(full_step) {
        return pv;
    }
    let step_x = [full_step[0], 0.0, 0.0];
    let step_z = [0.0, 0.0, full_step[2]];
    let can_x = step_x[0].abs() > 0.0001 && has_support(step_x);
    let can_z = step_z[2].abs() > 0.0001 && has_support(step_z);
    let mut safe = [0.0, 0.0, 0.0];
    if can_x && can_z {
        safe = if step_x[0].abs() >= step_z[2].abs() { step_x } else { step_z };
    } else if can_x {
        safe = step_x;
    } else if can_z {
        safe = step_z;
    }
    [safe[0] / dt, safe[1] / dt, safe[2] / dt]
}

/// `IsEdgeBalanceCandidate`.
pub fn is_edge_balance_candidate(
    cfg: &PlayerConfig,
    state: PlayerState,
    is_flying: bool,
    grounded: bool,
    grounded_by_ray: bool,
    grounded_by_collider: bool,
    velocity: [f32; 3],
) -> bool {
    if state != PlayerState::Game || is_flying {
        return false;
    }
    if !grounded {
        return false;
    }
    if grounded_by_ray || !grounded_by_collider {
        return false;
    }
    if velocity[1].abs() > cfg.edge_balance_max_vertical_speed {
        return false;
    }
    let planar_sqr = velocity[0] * velocity[0] + 0.0 * 0.0 + velocity[2] * velocity[2];
    if planar_sqr > cfg.edge_balance_max_planar_speed * cfg.edge_balance_max_planar_speed {
        return false;
    }
    true
}

/// Auto jump (disabled in the prefab: `autoJumpEnabled = false`): launch velocity for an obstacle of
/// `height_diff` above the feet, or `None` if not a candidate.
pub fn auto_jump_velocity(cfg: &PlayerConfig, height_diff: f32, gravity_y: f32) -> Option<f32> {
    if height_diff <= 0.05 {
        return None;
    }
    if height_diff > cfg.auto_jump_max_height {
        return None;
    }
    let g = gravity_y.abs();
    if g <= 0.0001 {
        return None;
    }
    let jump_height = (height_diff + cfg.auto_jump_clearance).clamp(0.10, cfg.auto_jump_max_height);
    Some((2.0 * g * jump_height).sqrt())
}

/// Convenience: `ToolType` used by this module's consumers is re-exported from `interact`.
pub type Tool = ToolType;

#[cfg(test)]
mod tests {
    use super::*;

    fn survival_player() -> (PlayerSurvival, SplitMixRng) {
        let mut p = PlayerSurvival::new();
        p.loading_completed();
        p.initialize(0.0, [0.0, 56.0, 0.0]);
        (p, SplitMixRng(12345))
    }

    #[test]
    fn config_matches_prefab_dump() {
        // parse ref/player.txt (first line is "prefab: ..."; JSON object follows, then physics lines)
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/ref/player.txt");
        let Ok(text) = std::fs::read_to_string(path) else { return };
        let json_start = text.find('{').unwrap();
        let mut it = serde_json::Deserializer::from_str(&text[json_start..]).into_iter::<serde_json::Value>();
        let v = it.next().unwrap().unwrap();
        let c = PlayerConfig::default();
        let f = |k: &str| v[k].as_f64().unwrap_or_else(|| panic!("missing {k}"));
        assert_eq!(c.hp as f64, f("HP"));
        assert_eq!(c.max_hp as f64, f("maxHP"));
        assert_eq!(c.hunger as f64, f("hunger"));
        assert_eq!(c.max_hunger as f64, f("maxHunger"));
        assert_eq!(c.move_speed as f64, f("moveSpeed"));
        assert_eq!(c.jump_force as f64, f("jumpForce"));
        assert_eq!(c.double_jump_window as f64, f("doubleJumpWindow"));
        assert_eq!(c.flight_vertical_speed as f64, f("flightVerticalSpeed"));
        assert_eq!(c.flight_horizontal_dampen as f64, f("flightHorizontalDampen"));
        assert_eq!(c.hunger_jump_drain as f64, f("hungerJumpDrain"));
        assert_eq!(c.hunger_idle_drain_per_second as f64, f("hungerIdleDrainPerSecond"));
        assert_eq!(c.hunger_run_drain_multiplier as f64, f("hungerRunDrainMultiplier"));
        assert_eq!(c.starvation_damage_seconds as f64, f("starvationDamageSeconds"));
        assert_eq!(c.max_freezing as f64, f("maxFreezing"));
        assert_eq!(c.thaw_per_second as f64, f("thawPerSecond"));
        assert_eq!(c.freezing_damage_seconds as f64, f("freezingDamageSeconds"));
        assert_eq!(c.freezing_damage_per_tick as f64, f("freezingDamagePerTick"));
        assert_eq!(c.freezing_tick_seconds as f64, f("freezingTickSeconds"));
        assert_eq!(c.crouch_speed as f64, f("crouchSpeed"));
        assert_eq!(c.acceleration as f64, f("acceleration"));
        assert_eq!(c.speed_damage_in_survival as f64, f("speedDamageInSurvival"));
        assert_eq!(c.speed_damage_in_creative as f64, f("speedDamageInCreative"));
        assert_eq!(c.regeneration_attempt_random_max_seconds as f64, f("regenerationAttemptRandomMaxSeconds"));
        assert_eq!(c.armor_weight_speed_penalty_percent_per_weight as f64, f("armorWeightSpeedPenaltyPercentPerWeight"));
        assert_eq!(c.hunger_candidate_queue_capacity as f64, f("hungerCandidateQueueCapacity"));
        // curve keys
        let keys = v["heightDamageCurve"]["m_Curve"].as_array().unwrap();
        let curve = AnimationCurve::height_damage_default();
        assert_eq!(keys.len(), curve.keys.len());
        for (k, j) in curve.keys.iter().zip(keys) {
            assert_eq!(k.time as f64, j["time"].as_f64().unwrap());
            assert_eq!(k.value as f64, j["value"].as_f64().unwrap());
            assert_eq!(k.in_slope as f64, j["inSlope"].as_f64().unwrap());
            assert_eq!(k.out_slope as f64, j["outSlope"].as_f64().unwrap());
        }
    }

    #[test]
    fn fall_damage_curve() {
        let c = AnimationCurve::height_damage_default();
        assert_eq!(fall_damage(&c, 4.9), 0);
        assert_eq!(fall_damage(&c, 5.0), 0);
        assert_eq!(fall_damage(&c, 6.0), 1);
        assert_eq!(fall_damage(&c, 7.0), 2);
        assert_eq!(fall_damage(&c, 10.0), 5);
        assert_eq!(fall_damage(&c, 100.0), 50);
        assert_eq!(fall_damage(&c, 500.0), 50); // clamped after last key
        assert_eq!(c.evaluate(0.0), 0.0);
        assert!((c.evaluate(8.0) - 3.0).abs() < 1e-5);
    }

    #[test]
    fn damage_and_armor() {
        let (mut p, _) = survival_player();
        assert_eq!((p.hp, p.max_hp, p.hunger, p.max_hunger), (25, 25, 16, 16));
        let r = p.get_damage(5, None);
        assert!(r.applied && r.final_damage == 5 && r.armor_durability_damage == 5);
        assert_eq!(p.hp, 20);
        // armor 30% on 10 dmg -> floor(10 - 3.0) = 7
        let armor = ArmorStats { defense: 30, weight: 10, durability_current: 5, durability_max: 10 };
        assert_eq!(damage_after_armor(10, Some(armor)), 7);
        // broken armor gives no defense
        assert_eq!(damage_after_armor(10, Some(ArmorStats { durability_current: 0, ..armor })), 10);
        // 1 damage vs 50% armor -> floor(0.5) = 0
        assert_eq!(damage_after_armor(1, Some(ArmorStats { defense: 50, ..armor })), 0);
        // bypass
        let r = p.get_damage_bypassing_armor(3);
        assert!(r.final_damage == 3 && r.armor_durability_damage == 0);
        // creative / zero / negative
        assert!(!p.get_damage(0, None).applied);
        assert!(!p.get_damage(-4, None).applied);
        p.apply_game_mode(GameMode::Creative, 1.0);
        assert!(!p.get_damage(5, None).applied);
        assert!(!p.try_apply_npc_contact_damage(5, None));
    }

    #[test]
    fn loading_protection_blocks_damage() {
        let mut p = PlayerSurvival::new();
        p.initialize(0.0, [0.0; 3]);
        assert!(!p.get_damage(5, None).applied);
        p.loading_completed();
        assert!(p.get_damage(5, None).applied);
    }

    #[test]
    fn death_and_respawn() {
        let (mut p, _) = survival_player();
        let r = p.get_damage(100, None);
        assert!(r.died && p.is_dead() && p.hp == 0);
        assert!(!p.is_regen_running() && !p.is_hunger_runtime_running());
        assert!(!p.get_damage(1, None).applied);
        p.hunger = 0;
        p.freezing = 10;
        p.finish_respawn(5.0);
        assert_eq!(p.state, PlayerState::Game);
        assert_eq!((p.hp, p.hunger, p.freezing), (25, 16, 0));
        assert!(p.is_regen_running() && p.is_hunger_runtime_running());
        assert_eq!(p.resolve_respawn_position([9.0, 9.0, 9.0]), [0.0, 56.0, 0.0]);
        p.set_respawn_point([f32::NAN, 0.0, 0.0]);
        assert_eq!(p.spawn_point, [0.0, 56.0, 0.0]);
        p.set_respawn_point([1.0, 2.0, 3.0]);
        assert_eq!(p.spawn_point, [1.0, 2.0, 3.0]);
    }

    #[test]
    fn fall_height_events() {
        let (mut p, _) = survival_player();
        // falling at 8 m/s
        assert!(!p.check_fall_height(false, -8.0, 60.0, None).applied);
        assert_eq!(p.last_vertical_velocity, 8.0);
        let r = p.check_fall_height(true, 0.0, 50.0, None);
        assert!(r.applied);
        assert_eq!(r.final_damage, 3);
        assert_eq!(p.hp, 22);
        assert_eq!(p.last_vertical_velocity, 0.0);
        // void
        p.check_fall_height(false, -1.0, -100.5, None);
        assert!(p.is_dead());
        // creative immune
        let (mut c, _) = survival_player();
        c.apply_game_mode(GameMode::Creative, 0.0);
        c.check_fall_height(false, -50.0, 0.0, None);
        assert_eq!(c.last_vertical_velocity, 0.0);
    }

    #[test]
    fn regeneration_math() {
        let (mut p, mut rng) = survival_player();
        p.hp = 10;
        assert!((p.regeneration_chance01() - 1.0).abs() < 1e-6);
        assert!((p.regeneration_hunger_queue_chance01() - 0.6).abs() < 1e-6);
        // delay = hp/maxHP * Range(2,6)
        let d = p.regeneration_attempt_delay_seconds(&mut rng);
        assert!(d >= 0.4 * 2.0 - 1e-4 && d <= 0.4 * 6.0 + 1e-4);
        assert!(p.regeneration(1) && p.hp == 11);
        p.hp = p.max_hp;
        assert!(!p.regeneration(1));
        assert!(!p.regeneration(0));
        p.hunger = 8;
        assert_eq!(p.regeneration_chance01(), 0.5);
        p.hunger = 0;
        assert_eq!(p.regeneration_chance01(), 0.0);
    }

    #[test]
    fn regeneration_loop_heals_over_time() {
        let (mut p, mut rng) = survival_player();
        p.hp = 5;
        let inp = SurvivalInput::default();
        let mut t = 0.0;
        while t < 120.0 {
            p.update(t, &inp, &mut rng);
            t += 0.1;
        }
        assert!(p.hp > 5);
        assert!(p.hp <= p.max_hp);
    }

    #[test]
    fn hunger_accumulation_rules() {
        let (mut p, _) = survival_player();
        // jump drain 0.25 -> 4 jumps = 1 candidate
        for _ in 0..3 {
            p.notify_jump_for_hunger(None);
        }
        assert_eq!(p.hunger_queue_len(), 0);
        p.notify_jump_for_hunger(None);
        assert_eq!(p.hunger_queue_len(), 1);
        // heavy armor weight 100 doubles the jump drain
        let heavy = ArmorStats { defense: 0, weight: 100, durability_current: 1, durability_max: 1 };
        assert_eq!(hunger_armor_multiplier(Some(heavy)), 2.0);
        p.notify_jump_for_hunger(Some(heavy));
        p.notify_jump_for_hunger(Some(heavy));
        assert_eq!(p.hunger_queue_len(), 2);
        // creative: no hunger
        p.apply_game_mode(GameMode::Creative, 0.0);
        let q = p.hunger_queue_len();
        p.notify_jump_for_hunger(None);
        assert_eq!(p.hunger_queue_len(), q);
    }

    #[test]
    fn hunger_drain_apply_and_starvation() {
        let (mut p, mut rng) = survival_player();
        p.hunger = 2;
        p.hunger_queue.push_back(HungerSource::Walk);
        assert!(p.try_apply_queued_hunger_drain_once());
        assert_eq!(p.hunger, 1);
        assert!(!p.try_apply_queued_hunger_drain_once()); // queue empty, no debt
        p.hunger_overflow_debt = 1;
        assert!(p.try_apply_queued_hunger_drain_once());
        assert_eq!(p.hunger, 0);
        assert!(p.is_starvation_running());
        // starvation: 1 dmg (armor bypass) every 3 s
        let hp0 = p.hp;
        let inp = SurvivalInput::default();
        p.update(10.0, &inp, &mut rng);
        assert_eq!(p.hp, hp0 - 1);
        p.update(11.0, &inp, &mut rng);
        assert_eq!(p.hp, hp0 - 1);
        p.update(13.1, &inp, &mut rng);
        assert_eq!(p.hp, hp0 - 2);
        // eating stops it
        assert!(p.consume_edible(3));
        assert_eq!(p.hunger, 3);
        assert!(!p.is_starvation_running());
    }

    #[test]
    fn eating_rules() {
        let (mut p, _) = survival_player();
        assert!(!p.consume_edible(5)); // full
        assert!(!p.can_start_eating());
        p.hunger = 10;
        assert!(p.can_start_eating());
        assert!(!p.consume_edible(0));
        assert!(p.consume_edible(12));
        assert_eq!(p.hunger, 22); // not clamped to max (faithful)
        p.apply_game_mode(GameMode::Creative, 0.0);
        p.hunger = 1;
        assert!(!p.consume_edible(3));
    }

    #[test]
    fn hunger_idle_drain_over_time() {
        let (mut p, mut rng) = survival_player();
        let inp = SurvivalInput::default();
        // standing still for 20 minutes: 1/120 per second -> ~10 points queued
        let mut t = 0.0;
        while t < 1200.0 {
            p.update(t, &inp, &mut rng);
            t += 0.1;
        }
        assert!(p.hunger < 16);
        assert!(p.hunger >= 4);
    }

    #[test]
    fn walking_and_running_drain_thresholds() {
        let (mut p, _) = survival_player();
        // simulate sampling at 0.25 s: planar speed 2.5 m/s (walk) vs 5.0 (run threshold = 2.5 * 1.25)
        p.tick_hunger_accumulators(0.25, [0.0, 0.0, 0.0], None); // initialises position
        for i in 1..=100 {
            p.tick_hunger_accumulators(0.25, [i as f32 * 0.625, 0.0, 0.0], None); // 2.5 m/s
        }
        // walk drain accumulated (0.00833*0.25 per sample ~ 0.208 total over 100 samples) and no run
        assert!(p.hunger_walk_acc > 0.0 || p.hunger_queue_len() > 0);
        assert_eq!(p.hunger_run_acc, 0.0);
        let (mut p2, _) = survival_player();
        p2.tick_hunger_accumulators(0.25, [0.0; 3], None);
        for i in 1..=100 {
            p2.tick_hunger_accumulators(0.25, [i as f32 * 1.25, 0.0, 0.0], None); // 5 m/s
        }
        assert!(p2.hunger_run_acc > 0.0 || p2.hunger_queue_len() > 0);
    }

    #[test]
    fn freezing_cycle() {
        let (mut p, mut rng) = survival_player();
        let inp = SurvivalInput::default();
        p.on_biome_changed(true, 0.0);
        let mut t = 0.0;
        // chance-based climb (freezing/max per attempt) takes ~54 s on average; allow up to 600 s
        while t < 600.0 && p.freezing < p.max_freezing {
            p.update(t, &inp, &mut rng);
            t += 0.1;
        }
        assert_eq!(p.freezing, 16);
        assert!(p.is_freezing_damage_running());
        // At max freezing the first tick hits immediately (C# coroutine runs its first iteration
        // synchronously), so hp_at_max already includes it. Next tick 5 s later, 2 dmg, armor bypassed.
        let hp_at_max = p.hp;
        p.update(t + 4.5, &inp, &mut rng);
        assert_eq!(p.hp, hp_at_max);
        p.update(t + 5.0, &inp, &mut rng);
        assert_eq!(p.hp, hp_at_max - 2);
        t += 5.0;
        // leave biome -> thaw 0.5/s
        p.on_biome_changed(false, t);
        let start = p.freezing;
        let mut tt = t;
        while tt < t + 10.0 {
            p.update(tt, &inp, &mut rng);
            tt += 0.1;
        }
        assert!(p.freezing < start);
        assert!(p.freezing <= 12 && p.freezing >= 9, "freezing={}", p.freezing);
        assert!(!p.is_freezing_damage_running());
    }

    #[test]
    fn freezing_chance_and_heat() {
        let (mut p, _) = survival_player();
        assert!((p.freezing_increase_chance01() - 1.0 / 16.0).abs() < 1e-6);
        p.freezing = 8;
        assert_eq!(p.freezing_increase_chance01(), 0.5);
        p.apply_heat_amount(0.5);
        assert_eq!(p.freezing, 8);
        p.apply_heat_amount(0.5);
        assert_eq!(p.freezing, 7);
        p.apply_heat_amount(2.0);
        assert_eq!(p.freezing, 5);
        p.apply_game_mode(GameMode::Creative, 0.0);
        p.apply_heat_amount(5.0);
        assert_eq!(p.freezing, 5);
        p.set_freezing(100, 0);
        assert_eq!(p.freezing, 16);
    }

    #[test]
    fn warming_halves_freezing_drain() {
        // Always-succeeding RNG: every attempt adds freezing, so the comparison is deterministic.
        struct AlwaysHit;
        impl Rng01 for AlwaysHit {
            fn value(&mut self) -> f32 { 0.0 }
        }
        let mut rng_a = AlwaysHit;
        let mut rng_b = AlwaysHit;
        let (mut a, _) = survival_player();
        let (mut b, _) = survival_player();
        a.on_biome_changed(true, 0.0);
        b.on_biome_changed(true, 0.0);
        let warm = SurvivalInput { warming_item_active: true, ..Default::default() };
        let cold = SurvivalInput::default();
        let mut t = 0.0;
        while t < 20.0 {
            a.update(t, &warm, &mut rng_a);
            b.update(t, &cold, &mut rng_b);
            t += 0.1;
        }
        assert!(a.freezing < b.freezing);
    }

    #[test]
    fn movement_speed_and_armor() {
        let cfg = PlayerConfig::default();
        let mut m = MovementState::new(&cfg);
        assert_eq!(m.effective_move_speed(&cfg, None), 3.5);
        m.walk_run_switch(true, PlayerState::Game);
        assert_eq!(m.effective_move_speed(&cfg, None), 5.0);
        m.walk_run_switch(false, PlayerState::Pause);
        assert_eq!(m.move_speed, 5.0);
        m.walk_run_switch(false, PlayerState::Game);
        assert_eq!(m.effective_move_speed(&cfg, None), 2.5);
        // armor weight 50 -> 10% per weight... 0.1 percent per weight -> 5% slower
        let armor = ArmorStats { defense: 0, weight: 50, durability_current: 1, durability_max: 1 };
        assert!((m.effective_move_speed(&cfg, Some(armor)) - 2.5 * 0.95).abs() < 1e-5);
        assert_eq!(armor_movement_speed_multiplier(Some(ArmorStats { weight: 2000, ..armor }), 0.1), 0.0);
        // crouch
        m.shift_held = true;
        m.update_crouch_state(true, PlayerState::Game, GameMode::Survival);
        assert!(m.is_crouching);
        assert_eq!(m.effective_move_speed(&cfg, None), 1.25);
        m.update_crouch_state(true, PlayerState::Game, GameMode::Spectator);
        assert!(!m.is_crouching);
        m.update_crouch_state(false, PlayerState::Game, GameMode::Survival); // shift but airborne
        assert!(!m.is_crouching);
        m.crouch_held = true;
        m.update_crouch_state(false, PlayerState::Game, GameMode::Survival);
        assert!(m.is_crouching);
        assert!(m.should_apply_crouch_edge_protection(&cfg, true, PlayerState::Game));
        assert!(!m.should_apply_crouch_edge_protection(&cfg, false, PlayerState::Game));
    }

    #[test]
    fn jump_timer_and_double_jump_flight() {
        let cfg = PlayerConfig::default();
        let mut m = MovementState::new(&cfg);
        // survival jump
        assert_eq!(m.on_jump_input(&cfg, true, 1.0, true, PlayerState::Game, GameMode::Survival), JumpAction::Jump);
        assert_eq!(m.on_jump_input(&cfg, true, 1.1, true, PlayerState::Game, GameMode::Survival), JumpAction::None); // 0.2 s timer
        assert_eq!(m.on_jump_input(&cfg, true, 1.25, true, PlayerState::Game, GameMode::Survival), JumpAction::Jump);
        assert_eq!(m.on_jump_input(&cfg, true, 5.0, false, PlayerState::Game, GameMode::Survival), JumpAction::None);
        // creative: jump, then second press within 0.25 s while airborne toggles flight
        let mut c = MovementState::new(&cfg);
        assert_eq!(c.on_jump_input(&cfg, true, 10.0, true, PlayerState::Game, GameMode::Creative), JumpAction::Jump);
        assert_eq!(c.on_jump_input(&cfg, false, 10.05, false, PlayerState::Game, GameMode::Creative), JumpAction::None);
        assert_eq!(c.on_jump_input(&cfg, true, 10.2, false, PlayerState::Game, GameMode::Creative), JumpAction::ToggleFlight(true));
        assert!(c.is_flying);
        // outside the window nothing happens, but the timestamp is refreshed
        let mut d = MovementState::new(&cfg);
        d.last_jump_pressed_time = 20.0;
        assert_eq!(d.on_jump_input(&cfg, true, 20.5, false, PlayerState::Game, GameMode::Creative), JumpAction::None);
        assert_eq!(d.last_jump_pressed_time, 20.5);
        // flight velocity: dampen 3.0, vertical speed 3.0
        c.ascend_held = true;
        let (v, dis) = c.flight_fixed_update(&cfg, GameMode::Creative, false, [1.0, 9.0, 2.0]);
        assert_eq!(v, [3.0, 3.0, 6.0]);
        assert!(!dis);
        c.ascend_held = false;
        c.descend_held = true;
        assert_eq!(c.flight_fixed_update(&cfg, GameMode::Creative, false, [0.0, 0.0, 0.0]).0[1], -3.0);
        // landing disables flight
        let (_, dis) = c.flight_fixed_update(&cfg, GameMode::Creative, true, [0.0; 3]);
        assert!(dis && !c.is_flying);
        // flight only in creative
        c.set_flying(true, GameMode::Survival);
        assert!(!c.is_flying);
        c.set_flying(true, GameMode::Creative);
        assert!(c.is_flying);
        // dead / wrong state: no jump
        let mut e = MovementState::new(&cfg);
        assert_eq!(e.on_jump_input(&cfg, true, 1.0, true, PlayerState::Dead, GameMode::Survival), JumpAction::None);
    }

    #[test]
    fn shift_descend_in_creative_flight() {
        let cfg = PlayerConfig::default();
        let mut m = MovementState::new(&cfg);
        m.is_flying = true;
        m.shift_held = true;
        m.update_descend_held_state(false, GameMode::Creative);
        assert!(m.descend_held);
        // shift while flying doesn't crouch
        m.update_crouch_state(false, PlayerState::Game, GameMode::Creative);
        assert!(!m.is_crouching);
        m.update_descend_held_state(true, GameMode::Creative);
        assert!(!m.descend_held);
    }

    #[test]
    fn velocity_integration() {
        let cfg = PlayerConfig::default();
        // accel 100 * 0.02 = 2.0 per fixed step towards 3.5
        let v = planar_velocity_step(&cfg, [0.0; 3], [3.5, 0.0, 0.0], true, false, 0.02);
        assert_eq!(v, [2.0, 0.0, 0.0]);
        let v = planar_velocity_step(&cfg, v, [3.5, 0.0, 0.0], true, false, 0.02);
        assert_eq!(v, [3.5, 0.0, 0.0]);
        // ice braking multiplier 0.1: decel 100*0.1*0.02 = 0.2
        let v = planar_velocity_step(&cfg, [3.5, 0.0, 0.0], [0.0; 3], true, true, 0.02);
        assert!((v[0] - 3.3).abs() < 1e-5);
        assert!(is_slippery_ground_block(crate::blocks::BUBBLE_ICE, false));
        assert!(!is_slippery_ground_block(crate::blocks::FROZEN_DIRT, false));
        assert!(is_slippery_ground_block(crate::blocks::FROZEN_DIRT, true));
    }

    #[test]
    fn crouch_edge_constraint() {
        // support only straight ahead in x: the z part is dropped
        let mut f = |d: [f32; 3]| d[2].abs() < 1e-6 && d[0] > 0.0;
        let v = constrain_crouch_planar_velocity([1.0, 0.0, 1.0], 0.02, &mut f);
        assert!((v[0] - 1.0).abs() < 1e-5 && v[2] == 0.0);
        let mut none = |_: [f32; 3]| false;
        assert_eq!(constrain_crouch_planar_velocity([1.0, 0.0, 1.0], 0.02, &mut none), [0.0, 0.0, 0.0]);
        let mut all = |_: [f32; 3]| true;
        assert_eq!(constrain_crouch_planar_velocity([1.0, 5.0, 1.0], 0.02, &mut all), [1.0, 0.0, 1.0]);
        let cfg = PlayerConfig::default();
        let (origins, req, dist) = crouch_support_rays(&cfg, [0.0, 0.0, 0.0], 0.4);
        assert_eq!(origins.len(), 5);
        assert_eq!(req, 3);
        assert!((dist - 0.65).abs() < 1e-5);
        assert!((origins[1][0] - 0.4 * 0.65).abs() < 1e-5);
        assert!((origins[1][1] - 0.2).abs() < 1e-6);
    }

    #[test]
    fn edge_balance_and_auto_jump() {
        let cfg = PlayerConfig::default();
        assert!(is_edge_balance_candidate(&cfg, PlayerState::Game, false, true, false, true, [0.1, 0.0, 0.0]));
        assert!(!is_edge_balance_candidate(&cfg, PlayerState::Game, false, true, true, true, [0.0; 3]));
        assert!(!is_edge_balance_candidate(&cfg, PlayerState::Game, false, true, false, true, [0.3, 0.0, 0.0]));
        assert!(!is_edge_balance_candidate(&cfg, PlayerState::Game, false, true, false, true, [0.0, 0.4, 0.0]));
        assert!(!cfg.auto_jump_enabled);
        let v = auto_jump_velocity(&cfg, 1.0, -9.81).unwrap();
        // jumpHeight = clamp(1.1, 0.1, 1.05) = 1.05
        assert!((v - (2.0f32 * 9.81 * 1.05).sqrt()).abs() < 1e-4);
        assert!(auto_jump_velocity(&cfg, 0.05, -9.81).is_none());
        assert!(auto_jump_velocity(&cfg, 1.2, -9.81).is_none());
    }

    #[test]
    fn mode_switch_toggles_loops() {
        let (mut p, mut rng) = survival_player();
        assert!(p.is_regen_running() && p.is_hunger_runtime_running());
        p.apply_game_mode(GameMode::Creative, 1.0);
        assert!(!p.is_regen_running() && !p.is_hunger_runtime_running() && !p.is_starvation_running());
        assert_eq!(p.block_speed_damage_for_mode(), p.cfg.speed_damage_in_creative);
        p.apply_game_mode(GameMode::Survival, 2.0);
        assert!(p.is_regen_running() && p.is_hunger_runtime_running());
        assert_eq!(p.block_speed_damage_for_mode(), 0.5);
        p.update(3.0, &SurvivalInput::default(), &mut rng);
        assert_eq!(p.npc_hit_knockback_multiplier(), 1.0);
    }
}
