//! Drops: generation from blocks, world drop entities (lifetime, merge, pickup), launch physics constants.
//!
//! Sources (C#): `Systems/World/WorldDropManager.cs` (RandomDrop, DeterministicRng, Hash64, singleplayer
//! pooled manager), `Gameplay/Drops/WorldDropManagerNet.cs`, `Gameplay/Drops/WorldDropNet.cs`,
//! `Gameplay/Drops/DropDataScript.cs`, `Gameplay/Drops/DropLaunchUtility.cs`,
//! `Core/Network/WorldBlockSync.cs` (`MakeDropContext`, `MakeDropJitter`), block drop tables from
//! `Systems/World/Blocks/BlockDataBase.cs`.
//!
//! Serialized values (scene / prefab) are used instead of C# initializers where they differ:
//! * `WorldDropManagerNet` in `NetworkGame.unity`: throwSpeed 2, spawnLaunchSpeedMin 1.25, Max 1, lifeTime 600.
//! * `WorldDropManager` in `Game.unity`: lifeTime 480, launch force 3.25..4, prewarm 64, hardCap 512,
//!   maxSpawnsPerFrame 16, budgetMsPerFrame 0.4.
//! * `Drop.prefab`: SphereCollider trigger radius 2.5 at scale 0.25 -> world radius 0.625, mass 1,
//!   constraints 112 (freeze rotation), WorldDropNet lifeTime 300 / startCooldown 0.75 / checkDelay 0.12.

// ---------------------------------------------------------------------------------------------
// Item ids used by block drop tables  // TODO unify with items module
// ---------------------------------------------------------------------------------------------

/// `ItemsDataBase.ItemType` numeric values needed by the block drop tables.
pub mod item {
    pub const DIRT_PART: i32 = 2;
    pub const STONE_PART: i32 = 22;
    pub const GRASS_PART: i32 = 42;
    pub const STICK: i32 = 82;
    pub const OAK_BOARDS_BLOCK: i32 = 111;
    pub const SAND_PART: i32 = 132;
    pub const CLAY: i32 = 262;
    pub const BRICK: i32 = 281;
    pub const BIRCH_BOARDS_BLOCK: i32 = 301;
    pub const PINE_BOARDS_BLOCK: i32 = 341;
    pub const SEQUOIA_BOARDS_BLOCK: i32 = 531;
    pub const ROWAN_BOARDS_BLOCK: i32 = 551;
    pub const SEA_BUCHTHORN_BOARDS: i32 = 592;
    pub const QUARTZ: i32 = 882;
}

// ---------------------------------------------------------------------------------------------
// Configuration constants (serialized values)
// ---------------------------------------------------------------------------------------------

/// `WorldDropManagerNet` (NetworkGame.unity).
pub const NET_THROW_SPEED: f32 = 2.0;
pub const NET_SPAWN_LAUNCH_SPEED_MIN: f32 = 1.25;
pub const NET_SPAWN_LAUNCH_SPEED_MAX: f32 = 1.0;
pub const NET_LIFE_TIME_SECONDS: f32 = 600.0;
pub const NET_SPAWN_RAYCAST_UP: f32 = 1.0;
pub const NET_SPAWN_RAYCAST_DOWN: f32 = 1.0;
pub const NET_GROUND_OFFSET: f32 = 0.15;
pub const NET_SNAP_TO_GROUND_ON_SPAWN: bool = false;
pub const NET_PENDING_POLL_INTERVAL: f32 = 0.2;
pub const NET_MAX_SPAWNS_PER_FRAME: i32 = 4;
pub const NET_SPAWN_WORK_BUDGET_MS: f32 = 1.0;
pub const NET_MAX_QUEUED_SPAWNS: usize = 512;

/// `WorldDropNet` fields: prefab overrides + C# initializers (pickupRequestInterval, mergeCheckDelay,
/// mergeRequestInterval are not serialized in the prefab).
pub const DROP_START_COOLDOWN: f32 = 0.75;
pub const DROP_CHECK_DELAY: f32 = 0.12;
pub const DROP_PICKUP_REQUEST_INTERVAL: f32 = 0.2;
pub const DROP_MERGE_CHECK_DELAY: f32 = 0.1;
pub const DROP_MERGE_REQUEST_INTERVAL: f32 = 0.08;
pub const DROP_PREFAB_LIFETIME: f32 = 300.0;
/// Drops below this world Y are destroyed (`transform.position.y < -100f`).
pub const DROP_KILL_Y: f32 = -100.0;
/// Pickup trigger: `SphereCollider.radius (2.5) * transform.localScale (0.25)`.
pub const DROP_PICKUP_TRIGGER_RADIUS_LOCAL: f32 = 2.5;
pub const DROP_SCALE: f32 = 0.25;
pub const DROP_PICKUP_TRIGGER_RADIUS_WORLD: f32 = DROP_PICKUP_TRIGGER_RADIUS_LOCAL * DROP_SCALE;
/// Server side pickup range: `sqr > 9f` rejects, i.e. 3 metres.
pub const SERVER_PICKUP_MAX_SQR_DISTANCE: f32 = 9.0;
/// Drop Rigidbody (Drop.prefab): mass 1, linear damping 0, angular damping 0.05, gravity on.
pub const DROP_RB_MASS: f32 = 1.0;
pub const DROP_RB_LINEAR_DAMPING: f32 = 0.0;
pub const DROP_RB_ANGULAR_DAMPING: f32 = 0.05;
pub const DROP_RB_CONSTRAINTS_FREEZE_ROTATION: i32 = 112;
/// Gravity in the project (`ref/player.txt`).
pub const GRAVITY_Y: f32 = -9.81;

/// Singleplayer `WorldDropManager` (Game.unity) / `DropDataScript`.
pub const SP_LIFE_TIME_SECONDS: f32 = 480.0;
pub const SP_SPAWN_LAUNCH_FORCE_MIN: f32 = 3.25;
pub const SP_SPAWN_LAUNCH_FORCE_MAX: f32 = 4.0;
pub const SP_PREWARM: i32 = 64;
pub const SP_HARD_CAP: i32 = 512;
pub const SP_MAX_SPAWNS_PER_FRAME: i32 = 16;
pub const SP_BUDGET_MS_PER_FRAME: f32 = 0.4;
/// `DropDataScript` initializers.
pub const SP_DROP_START_COOLDOWN: f32 = 1.0;
pub const SP_DROP_CHECK_DELAY: f32 = 0.1;
pub const SP_DROP_DEFAULT_LIFETIME: f32 = 30.0;
/// `BranchEndMap` checks every 60 s (real time) for `y < -100`.
pub const SP_END_MAP_CHECK_SECONDS: f32 = 60.0;

// ---------------------------------------------------------------------------------------------
// Hashing / RNG
// ---------------------------------------------------------------------------------------------

/// `Hash64.Mix`.
#[inline]
pub fn hash64_mix(mut a: u64, b: u64) -> u64 {
    a ^= b.wrapping_add(0x9e3779b97f4a7c15).wrapping_add(a << 6).wrapping_add(a >> 2);
    a
}

/// Unity `Mathf.RoundToInt` (banker's rounding).
#[inline]
fn round_to_int(v: f32) -> i32 {
    v.round_ties_even() as i32
}

/// `Hash64.FromVector3`.
pub fn hash64_from_vector3(v: [f32; 3]) -> u64 {
    let x = round_to_int(v[0] * 1000.0);
    let y = round_to_int(v[1] * 1000.0);
    let z = round_to_int(v[2] * 1000.0);
    let mut h: u64 = 1469598103934665603;
    h = hash64_mix(h, x as u32 as u64);
    h = hash64_mix(h, y as u32 as u64);
    h = hash64_mix(h, z as u32 as u64);
    h
}

/// SplitMix64 as used in `RandomDrop.SplitMix64` and `DropLaunchUtility.SplitMix64`.
#[inline]
pub fn splitmix64(x: u64) -> u64 {
    let x = x.wrapping_add(0x9E3779B97F4A7C15);
    let mut z = x;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
    z ^ (z >> 31)
}

/// `WorldDropManager.DeterministicRng` (private nested class). Stateful: every `Next64` advances `_state`.
#[derive(Clone, Debug)]
pub struct DeterministicRng {
    state: u64,
}

impl DeterministicRng {
    /// `new DeterministicRng(seed)`.
    pub fn new(seed: i32) -> Self {
        Self { state: (seed as u32 as u64).wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407) }
    }

    fn next64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E3779B97F4A7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        z ^ (z >> 31)
    }

    fn next64_ctx(&mut self, context: u64) -> u64 {
        let mut h = hash64_mix(self.next64(), context);
        h ^= h >> 33;
        h = h.wrapping_mul(0xff51afd7ed558ccd);
        h ^= h >> 33;
        h = h.wrapping_mul(0xc4ceb9fe1a85ec53);
        h ^= h >> 33;
        h
    }

    /// `RangeInclusive(min, max)`.
    pub fn range_inclusive(&mut self, min: i32, max: i32) -> i32 {
        if min >= max {
            return min;
        }
        let span = (max.wrapping_sub(min).wrapping_add(1)) as u32;
        min.wrapping_add((self.next64() % span as u64) as i32)
    }

    /// `RangeInclusive(min, max, context)`.
    pub fn range_inclusive_ctx(&mut self, min: i32, max: i32, context: u64) -> i32 {
        if min >= max {
            return min;
        }
        let span = (max.wrapping_sub(min).wrapping_add(1)) as u32;
        min.wrapping_add((self.next64_ctx(context) % span as u64) as i32)
    }
}

/// `WorldBlockSync.MakeDropContext`.
pub fn make_drop_context(seed: i32, chunk: [i32; 3], local: [i32; 3], block_type: i32, item_type: i32, i: i32) -> u64 {
    let mut h: u64 = 1469598103934665603;
    let mut mix = |v: u64| {
        h ^= v;
        h = h.wrapping_mul(1099511628211);
    };
    mix(seed as u32 as u64);
    mix(chunk[0] as u32 as u64);
    mix(chunk[1] as u32 as u64);
    mix(chunk[2] as u32 as u64);
    mix(local[0] as u32 as u64);
    mix(local[1] as u32 as u64);
    mix(local[2] as u32 as u64);
    mix(block_type as u32 as u64);
    mix(item_type as u32 as u64);
    mix(i as u32 as u64);
    h
}

/// `WorldBlockSync.MakeDropJitter` (the caller then overrides `y = 0.15`).
pub fn make_drop_jitter(h: u64) -> [f32; 3] {
    let fx = ((h & 1023) as f32 / 1023.0 - 0.5) * 0.24;
    let fz = (((h >> 10) & 1023) as f32 / 1023.0 - 0.5) * 0.24;
    [fx, 0.15, fz]
}

// ---------------------------------------------------------------------------------------------
// RandomDrop
// ---------------------------------------------------------------------------------------------

/// `WorldDropManager.RandomDrop`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RandomDrop {
    /// `ItemsDataBase.ItemType` numeric value.
    pub item: i32,
    pub min_drop: i32,
    pub max_drop: i32,
    /// `[Range(0,1)]`; the constructors set 1. A value `<= 0` also means "always".
    pub chance: f32,
}

impl RandomDrop {
    /// `RandomDrop(item, minDrop, maxDrop)` (swaps when min > max, chance = 1).
    pub const fn range(item: i32, min_drop: i32, max_drop: i32) -> Self {
        if min_drop > max_drop {
            Self { item, min_drop: max_drop, max_drop: min_drop, chance: 1.0 }
        } else {
            Self { item, min_drop, max_drop, chance: 1.0 }
        }
    }

    /// `RandomDrop(item, count)`.
    pub const fn count(item: i32, count: i32) -> Self {
        Self { item, min_drop: count, max_drop: count, chance: 1.0 }
    }

    /// `RollChance`. `context = Some(ctx)` is the deterministic variant. `rng = None` = no
    /// `WorldDropManager.Instance` (falls back to `UnityEngine.Random.value`, supplied by `fallback_random`).
    fn roll_chance(&self, context: Option<u64>, rng: Option<&mut DeterministicRng>, fallback_random: &mut dyn FnMut() -> f32) -> bool {
        if self.chance <= 0.0 {
            return true;
        }
        let p = self.chance.clamp(0.0, 1.0);
        if p >= 1.0 {
            return true;
        }
        if p <= 0.0 {
            return false;
        }
        if let Some(rng) = rng {
            let roll = match context {
                Some(c) => rng.range_inclusive_ctx(0, 9999, c),
                None => rng.range_inclusive(0, 9999),
            };
            let threshold = round_to_int(p * 9999.0);
            return roll < threshold;
        }
        fallback_random() < p
    }

    /// `GetCount()` (non-deterministic). With no manager instance (`rng == None`) the C# returns `minDrop`.
    pub fn get_count(&self, mut rng: Option<&mut DeterministicRng>, fallback_random: &mut dyn FnMut() -> f32) -> i32 {
        if !self.roll_chance(None, rng.as_deref_mut(), fallback_random) {
            return 0;
        }
        if self.min_drop == self.max_drop {
            return self.min_drop;
        }
        match rng {
            Some(r) => r.range_inclusive(self.min_drop, self.max_drop),
            None => self.min_drop,
        }
    }

    /// `DeterministicCount(context)`.
    ///
    /// `rng`: the singleplayer `WorldDropManager.Instance._rng` (`Game.unity`). In the networked scene
    /// there is no `WorldDropManager` instance, so pass `None`: then `SplitMix64(context) % span` is used.
    pub fn deterministic_count(&self, context: u64, mut rng: Option<&mut DeterministicRng>) -> i32 {
        let mut no_random = || 0.0f32;
        // Without a manager the C# falls back to UnityEngine.Random.value only for chance < 1 (never the
        // case for the block tables); 0.0 keeps it deterministic.
        if !self.roll_chance(Some(context), rng.as_deref_mut(), &mut no_random) {
            return 0;
        }
        if self.min_drop == self.max_drop {
            return self.min_drop;
        }
        let (min_drop, max_drop) = if self.min_drop > self.max_drop { (self.max_drop, self.min_drop) } else { (self.min_drop, self.max_drop) };

        if let Some(r) = rng {
            return r.range_inclusive_ctx(min_drop, max_drop, context);
        }

        let span = (max_drop.wrapping_sub(min_drop).wrapping_add(1)) as u32;
        let r = splitmix64(context);
        min_drop.wrapping_add((r % span as u64) as i32)
    }
}

// ---------------------------------------------------------------------------------------------
// Block drop tables (BlockDataBase.cs)  // TODO unify with items module
// ---------------------------------------------------------------------------------------------

use crate::blocks as b;
use item as it;

static D_GRASS: [RandomDrop; 2] = [RandomDrop::range(it::DIRT_PART, 6, 8), RandomDrop::range(it::GRASS_PART, 1, 2)];
static D_GRASS_TILLED: [RandomDrop; 1] = [RandomDrop::range(it::GRASS_PART, 1, 2)];
static D_DIRT: [RandomDrop; 1] = [RandomDrop::range(it::DIRT_PART, 6, 10)];
static D_STONE: [RandomDrop; 1] = [RandomDrop::range(it::STONE_PART, 6, 10)];
static D_FOREST_FLOOR: [RandomDrop; 3] = [
    RandomDrop::range(it::DIRT_PART, 4, 6),
    RandomDrop::range(it::STICK, 0, 2),
    RandomDrop::range(it::STONE_PART, 0, 2),
];
static D_FOREST_FLOOR_TILLED: [RandomDrop; 2] = [RandomDrop::range(it::STICK, 0, 2), RandomDrop::range(it::STONE_PART, 0, 2)];
static D_OAK: [RandomDrop; 1] = [RandomDrop::count(it::OAK_BOARDS_BLOCK, 1)];
static D_SAND: [RandomDrop; 1] = [RandomDrop::range(it::SAND_PART, 6, 10)];
static D_CLAY: [RandomDrop; 1] = [RandomDrop::range(it::CLAY, 6, 10)];
static D_BRICK: [RandomDrop; 1] = [RandomDrop::count(it::BRICK, 6)];
static D_BIRCH: [RandomDrop; 1] = [RandomDrop::count(it::BIRCH_BOARDS_BLOCK, 1)];
static D_PINE: [RandomDrop; 1] = [RandomDrop::count(it::PINE_BOARDS_BLOCK, 1)];
static D_SEQUOIA: [RandomDrop; 1] = [RandomDrop::count(it::SEQUOIA_BOARDS_BLOCK, 1)];
static D_ROWAN: [RandomDrop; 1] = [RandomDrop::count(it::ROWAN_BOARDS_BLOCK, 1)];
static D_SEA_BUCHTHORN: [RandomDrop; 1] = [RandomDrop::count(it::SEA_BUCHTHORN_BOARDS, 1)];
static D_QUARTZ: [RandomDrop; 1] = [RandomDrop::count(it::QUARTZ, 6)];

/// `BlockDefinition.DropItems` (`None` = null list: Air, BubbleIce).
pub fn block_drop_items(block: u8) -> Option<&'static [RandomDrop]> {
    match block {
        b::GRASS | b::TAIGA_GRASS | b::FROZEN_GRASS => Some(&D_GRASS),
        b::DIRT | b::TILLED_DIRT | b::FROZEN_DIRT => Some(&D_DIRT),
        b::STONE | b::FROZEN_STONE => Some(&D_STONE),
        b::FOREST_FLOOR => Some(&D_FOREST_FLOOR),
        b::OAK_BOARDS => Some(&D_OAK),
        b::SAND => Some(&D_SAND),
        b::CLAY => Some(&D_CLAY),
        b::BRICK_BLOCK => Some(&D_BRICK),
        b::BIRCH_BOARDS => Some(&D_BIRCH),
        b::PINE_BOARDS => Some(&D_PINE),
        b::SEQUOIA_BOARDS => Some(&D_SEQUOIA),
        b::ROWAN_BOARDS => Some(&D_ROWAN),
        b::SEA_BUCHTHORN_BOARDS => Some(&D_SEA_BUCHTHORN),
        b::QUARTZ_BRICKS => Some(&D_QUARTZ),
        _ => None,
    }
}

/// `BlockDefinition.TilledDropItems`.
pub fn block_tilled_drop_items(block: u8) -> Option<&'static [RandomDrop]> {
    match block {
        b::GRASS | b::TAIGA_GRASS | b::FROZEN_GRASS => Some(&D_GRASS_TILLED),
        b::FOREST_FLOOR => Some(&D_FOREST_FLOOR_TILLED),
        _ => None,
    }
}

/// One generated drop stack of a block.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GeneratedDrop {
    pub item: i32,
    pub count: i32,
    /// World spawn origin (block centre + 0.75 up + jitter with y = 0.15).
    pub origin: [f32; 3],
}

/// Generate the drops a block yields when broken (`tilled = false`) or tilled (`tilled = true`) at the given
/// chunk/local position (`WorldBlockSync.OnServerBlockEditRequest`). Uses the exact deterministic RNG usage
/// (`DeterministicCount(MakeDropContext(...))`, entry index `i`, count <= 0 skipped).
pub fn generate_block_drops(
    world_seed: i32,
    chunk: [i32; 3],
    local: [i32; 3],
    block_type: u8,
    tilled: bool,
    mut rng: Option<&mut DeterministicRng>,
) -> Vec<GeneratedDrop> {
    let table = if tilled { block_tilled_drop_items(block_type) } else { block_drop_items(block_type) };
    let mut out = Vec::new();
    let Some(table) = table else { return out };
    let world_pos = [
        (chunk[0] * 16 + local[0]) as f32 + 0.5,
        local[1] as f32 + 0.75,
        (chunk[2] * 16 + local[2]) as f32 + 0.5,
    ];
    for (i, rd) in table.iter().enumerate() {
        let h = make_drop_context(world_seed, chunk, local, block_type as i32, rd.item, i as i32);
        let cnt = rd.deterministic_count(h, rng.as_deref_mut());
        if cnt <= 0 {
            continue;
        }
        let mut jitter = make_drop_jitter(h);
        jitter[1] = 0.15;
        out.push(GeneratedDrop {
            item: rd.item,
            count: cnt,
            origin: [world_pos[0] + jitter[0], world_pos[1] + jitter[1], world_pos[2] + jitter[2]],
        });
    }
    out
}

// ---------------------------------------------------------------------------------------------
// DropLaunchUtility
// ---------------------------------------------------------------------------------------------

#[inline]
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t.clamp(0.0, 1.0)
}

#[inline]
fn sqr_mag(v: [f32; 3]) -> f32 {
    v[0] * v[0] + v[1] * v[1] + v[2] * v[2]
}

#[inline]
fn vec_normalized(v: [f32; 3]) -> [f32; 3] {
    let mag = sqr_mag(v).sqrt();
    if mag > 1e-5 {
        [v[0] / mag, v[1] / mag, v[2] / mag]
    } else {
        [0.0, 0.0, 0.0]
    }
}

/// `DropLaunchUtility.Hash01`: `(float)(SplitMix64(key) / (double)ulong.MaxValue)`.
pub fn hash01(key: u64) -> f32 {
    let hash = splitmix64(key);
    (hash as f64 / u64::MAX as f64) as f32
}

fn hash_to_horizontal(key: u64) -> [f32; 3] {
    let angle = hash01(key) * std::f32::consts::PI * 2.0;
    [(angle as f64).cos() as f32, 0.0, (angle as f64).sin() as f32]
}

/// `DropLaunchUtility.BuildDirection`.
pub fn build_direction(key: u64, preferred_direction: [f32; 3]) -> [f32; 3] {
    let mut horizontal = [preferred_direction[0], 0.0, preferred_direction[2]];
    if sqr_mag(horizontal) <= 0.0001 {
        horizontal = hash_to_horizontal(key ^ 0xD1B54A32D192ED03);
    } else {
        horizontal = vec_normalized(horizontal);
    }

    // Vector3.Cross(Vector3.up, horizontal)
    let mut side = [horizontal[2], 0.0 * horizontal[0] - 0.0 * horizontal[2], -horizontal[0]];
    if sqr_mag(side) <= 0.0001 {
        side = hash_to_horizontal(key ^ 0x94D049BB133111EB);
    } else {
        side = vec_normalized(side);
    }

    let mut side_amount = lerp(0.18, 0.4, hash01(key ^ 0xDB4F0B9175AE2165));
    if ((key >> 1) & 1) == 0 {
        side_amount = -side_amount;
    }

    let up_amount = lerp(0.95, 1.15, hash01(key ^ 0x9E3779B97F4A7C15));
    let forward_amount = if sqr_mag(preferred_direction) > 0.0001 {
        lerp(0.9, 1.1, hash01(key ^ 0xBF58476D1CE4E5B9))
    } else {
        lerp(0.85, 1.0, hash01(key ^ 0x94D049BB133111EB))
    };

    let result = [
        horizontal[0] * forward_amount + side[0] * side_amount + 0.0 * up_amount,
        horizontal[1] * forward_amount + side[1] * side_amount + 1.0 * up_amount,
        horizontal[2] * forward_amount + side[2] * side_amount + 0.0 * up_amount,
    ];
    if sqr_mag(result) > 0.0001 {
        vec_normalized(result)
    } else {
        [0.0, 1.0, 0.0]
    }
}

/// `DropLaunchUtility.BuildForce`.
pub fn build_force(key: u64, min: f32, max: f32) -> f32 {
    let min = min.max(0.0);
    let max = max.max(min);
    lerp(min, max, hash01(key ^ 0x60BEE2BEE120FC15))
}

/// `DropLaunchUtility.BuildFallbackKey`.
pub fn build_fallback_key(origin: [f32; 3], item_index: i32, count: i32, durability: i32, max_durability: i32) -> u64 {
    let mut hash: u64 = 1469598103934665603;
    let mut mix = |v: i32| {
        hash ^= v as u32 as u64;
        hash = hash.wrapping_mul(1099511628211);
    };
    mix(round_to_int(origin[0] * 1000.0));
    mix(round_to_int(origin[1] * 1000.0));
    mix(round_to_int(origin[2] * 1000.0));
    mix(item_index);
    mix(count);
    mix(durability);
    mix(max_durability);
    hash
}

// ---------------------------------------------------------------------------------------------
// Singleplayer WorldDropManager (pooled) - ids and spawn parameters
// ---------------------------------------------------------------------------------------------

/// State of the singleplayer `WorldDropManager` that influences determinism (`_seed`, `_seq`, `_rng`).
#[derive(Clone, Debug)]
pub struct SpDropManager {
    pub seed: i32,
    pub seq: u64,
    pub rng: DeterministicRng,
}

/// A queued spawn request (`SpawnRequest`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpSpawnRequest {
    pub id: u64,
    pub item_type: i32,
    pub count: i32,
    pub pos: [f32; 3],
    pub dir: [f32; 3],
    pub force: f32,
    pub thrown: bool,
    pub ttl: f32,
}

impl SpDropManager {
    pub fn new(seed: i32) -> Self {
        Self { seed, seq: 0, rng: DeterministicRng::new(seed) }
    }

    /// `ResetForSeed`.
    pub fn reset_for_seed(&mut self, new_seed: i32) {
        self.seed = new_seed;
        self.rng = DeterministicRng::new(new_seed);
        self.seq = 0;
    }

    /// `NextId(pos, data, thrown)`.
    pub fn next_id(&mut self, pos: [f32; 3], item_type: i32, count: i32, thrown: bool) -> u64 {
        let mut id: u64 = 1469598103934665603;
        let mut mix = |v: u64| {
            id ^= v;
            id = id.wrapping_mul(1099511628211);
        };
        mix(self.seed as u32 as u64);
        self.seq = self.seq.wrapping_add(1);
        mix(self.seq);
        mix(hash64_from_vector3(pos));
        mix(item_type as u32 as u64);
        mix(count as u32 as u64);
        mix(if thrown { 1 } else { 0 });
        id
    }

    /// `SpawnDrop(drop, position)`: id, launch direction/force from `DropLaunchUtility`, ttl = life time.
    pub fn spawn_drop(&mut self, item_type: i32, count: i32, position: [f32; 3]) -> SpSpawnRequest {
        let id = self.next_id(position, item_type, count, false);
        let dir = build_direction(id, [0.0, 0.0, 0.0]);
        let force = build_force(id, SP_SPAWN_LAUNCH_FORCE_MIN, SP_SPAWN_LAUNCH_FORCE_MAX);
        SpSpawnRequest { id, item_type, count, pos: position, dir, force, thrown: true, ttl: SP_LIFE_TIME_SECONDS }
    }

    /// `ThrowOutDrop(drop, startPos, direction, force)`.
    pub fn throw_out_drop(&mut self, item_type: i32, count: i32, start_pos: [f32; 3], direction: [f32; 3], force: f32) -> SpSpawnRequest {
        let id = self.next_id(start_pos, item_type, count, true);
        SpSpawnRequest { id, item_type, count, pos: start_pos, dir: direction, force, thrown: true, ttl: SP_LIFE_TIME_SECONDS }
    }
}

/// Launch velocity actually applied to the rigidbody as an impulse: `dir.normalized * force` (ForceMode.Impulse
/// with mass 1 -> velocity change = force / mass). `dir` falls back to up when it is zero.
pub fn sp_launch_impulse(dir: [f32; 3], force: f32) -> [f32; 3] {
    let d = if sqr_mag(dir) > 0.0 { vec_normalized(dir) } else { [0.0, 1.0, 0.0] };
    [d[0] * force, d[1] * force, d[2] * force]
}

// ---------------------------------------------------------------------------------------------
// WorldDropManagerNet: spawn planning
// ---------------------------------------------------------------------------------------------

/// Launch parameters resolved in `ServerSpawnDrop`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NetSpawnPlan {
    /// Resolved launch direction (normalised) - `dir` argument or the hashed default.
    pub dir: [f32; 3],
    /// Resolved launch speed.
    pub speed: f32,
    /// Final initial velocity (`dir.normalized * speed` when speed > 0.001 and dir non-zero, else zero).
    pub velocity: [f32; 3],
    /// Expiry in unix ms (0 = no save manager / life time <= 0.01).
    pub expire_at_utc_ms: i64,
}

/// Port of the parameter resolution in `WorldDropManagerNet.ServerSpawnDrop`.
///
/// `drop_id`: id from `SaveManager.AllocateDropId()` (0 without save manager). `custom_throw_speed` < 0 means
/// "none". `now_utc_ms`: current unix time in ms. `has_save_manager` selects id/expiry allocation.
#[allow(clippy::too_many_arguments)]
pub fn plan_net_spawn(
    drop_id: u64,
    has_save_manager: bool,
    index: i32,
    count: i32,
    durability: i32,
    max_durability: i32,
    instance_id: u64,
    origin: [f32; 3],
    dir: [f32; 3],
    custom_throw_speed: f32,
    now_utc_ms: i64,
) -> NetSpawnPlan {
    let life_time = NET_LIFE_TIME_SECONDS;
    let expire_at = if has_save_manager && life_time > 0.01 { now_utc_ms + (life_time * 1000.0) as i64 } else { 0 };

    let use_default_launch = sqr_mag(dir) <= 0.0001;
    let launch_key = if drop_id != 0 {
        drop_id
    } else {
        build_fallback_key(origin, index, count, durability, max_durability) ^ instance_id
    };
    let resolved_dir = if use_default_launch { build_direction(launch_key, [0.0, 0.0, 0.0]) } else { vec_normalized(dir) };
    let resolved_speed = if use_default_launch {
        build_force(launch_key, NET_SPAWN_LAUNCH_SPEED_MIN, NET_SPAWN_LAUNCH_SPEED_MAX)
    } else if custom_throw_speed > 0.0 {
        custom_throw_speed
    } else {
        NET_THROW_SPEED
    };

    let mut vel = [0.0; 3];
    if resolved_speed > 0.001 && sqr_mag(resolved_dir) > 0.001 {
        let n = vec_normalized(resolved_dir);
        vel = [n[0] * resolved_speed, n[1] * resolved_speed, n[2] * resolved_speed];
    }
    NetSpawnPlan { dir: resolved_dir, speed: resolved_speed, velocity: vel, expire_at_utc_ms: expire_at }
}

// ---------------------------------------------------------------------------------------------
// WorldDropNet / manager: drop entity state, merge, pickup, lifetime
// ---------------------------------------------------------------------------------------------

/// Server-side state of a world drop (`WorldDropNet`).
#[derive(Clone, Debug, PartialEq)]
pub struct DropEntity {
    pub net_id: u32,
    pub drop_id: u64,
    pub index: i32,
    pub count: i32,
    pub durability: i32,
    pub max_durability: i32,
    pub instance_id: u64,
    pub pos: [f32; 3],
    pub expire_at_utc_ms: i64,
    /// `pickupEnabled` (false during the start cooldown).
    pub pickup_enabled: bool,
    pub pickup_reserved: bool,
    pub merge_reserved: bool,
    /// `HasValidItem()`.
    pub valid_item: bool,
    /// `sphereCollider.enabled` (the trigger follows `pickupEnabled` through a SyncVar hook).
    pub collider_enabled: bool,
    /// Seconds since spawn (to evaluate the start cooldown).
    pub age: f32,
}

impl DropEntity {
    /// Fresh drop: pickup disabled until `startCooldown` has elapsed.
    pub fn new(net_id: u32, drop_id: u64, index: i32, count: i32, pos: [f32; 3], expire_at_utc_ms: i64) -> Self {
        Self {
            net_id,
            drop_id,
            index,
            count,
            durability: 0,
            max_durability: 0,
            instance_id: 0,
            pos,
            expire_at_utc_ms,
            pickup_enabled: false,
            pickup_reserved: false,
            merge_reserved: false,
            valid_item: true,
            collider_enabled: false,
            age: 0.0,
        }
    }

    /// Advance time; enables pickup after `ServerStartCooldown` (0.75 s).
    pub fn tick(&mut self, dt: f32) {
        self.age += dt;
        if !self.pickup_enabled && !self.pickup_reserved && !self.merge_reserved && self.age >= DROP_START_COOLDOWN {
            self.pickup_enabled = true;
            self.collider_enabled = true;
        }
    }

    /// Expired by wall clock (`ServerLifeByExpireAt`): `remainMs <= 0`.
    pub fn is_expired(&self, now_utc_ms: i64) -> bool {
        self.expire_at_utc_ms > 0 && self.expire_at_utc_ms - now_utc_ms <= 0
    }

    /// Next sleep of `ServerLifeByExpireAt`: `Mathf.Clamp(remainMs / 1000f, 0.2f, 2.0f)`.
    pub fn expiry_poll_sleep(&self, now_utc_ms: i64) -> f32 {
        let remain = (self.expire_at_utc_ms - now_utc_ms) as f32;
        (remain / 1000.0).clamp(0.2, 2.0)
    }

    /// `Update`: destroy when below the world.
    pub fn is_below_world(&self) -> bool {
        self.pos[1] < DROP_KILL_Y
    }

    /// `ServerCanBePickedUp`.
    pub fn can_be_picked_up(&self) -> bool {
        self.pickup_enabled && !self.pickup_reserved && !self.merge_reserved && self.count > 0 && self.valid_item && self.collider_enabled
    }

    /// `ServerCanParticipateInMerge` (same condition set).
    pub fn can_participate_in_merge(&self) -> bool {
        self.can_be_picked_up()
    }

    /// `ServerTryBeginPickupReservation`.
    pub fn try_begin_pickup_reservation(&mut self) -> bool {
        if self.pickup_reserved || self.merge_reserved {
            return false;
        }
        if !self.can_be_picked_up() {
            return false;
        }
        self.pickup_reserved = true;
        self.pickup_enabled = false;
        self.collider_enabled = false;
        true
    }

    /// `ServerReleasePickupReservation`.
    pub fn release_pickup_reservation(&mut self) {
        if !self.pickup_reserved {
            return;
        }
        self.pickup_reserved = false;
        if !self.merge_reserved && self.count > 0 && self.valid_item {
            self.pickup_enabled = true;
            self.collider_enabled = true;
        }
    }

    /// `ServerTryBeginMergeReservation`.
    pub fn try_begin_merge_reservation(&mut self) -> bool {
        if self.merge_reserved || self.pickup_reserved {
            return false;
        }
        if !self.can_participate_in_merge() {
            return false;
        }
        self.merge_reserved = true;
        self.pickup_enabled = false;
        self.collider_enabled = false;
        true
    }

    /// `ServerReleaseMergeReservation`.
    pub fn release_merge_reservation(&mut self) {
        if !self.merge_reserved {
            return;
        }
        self.merge_reserved = false;
        if !self.pickup_reserved && self.count > 0 && self.valid_item {
            self.pickup_enabled = true;
            self.collider_enabled = true;
        }
    }

    /// `ServerConsumeCount(want, out consumed)`: returns `(ok, consumed, destroyed)`.
    pub fn consume_count(&mut self, want: i32) -> (bool, i32, bool) {
        if want <= 0 || self.count <= 0 {
            return (false, 0, false);
        }
        let consumed = want.min(self.count);
        self.count -= consumed;
        if self.count > 0 {
            return (true, consumed, false);
        }
        self.count = 0;
        (true, consumed, true)
    }
}

/// Client-side pickup request gating (`WorldDropNet.TryRequestPickup` + `PlayerInventoryNet.CanRequestWorldDropPickup`).
#[allow(clippy::too_many_arguments)]
pub fn client_can_request_pickup(
    drop: &DropEntity,
    now_unscaled: f32,
    next_pickup_request_time: f32,
    other_is_local_player_inventory: bool,
    inventory_owned: bool,
    pickup_blocked_until_respawn: bool,
    player_dead: bool,
) -> bool {
    if !drop.pickup_enabled || drop.count <= 0 || !drop.valid_item || !drop.collider_enabled {
        return false;
    }
    if now_unscaled < next_pickup_request_time {
        return false;
    }
    if !other_is_local_player_inventory {
        return false;
    }
    if !inventory_owned || pickup_blocked_until_respawn || player_dead {
        return false;
    }
    true
}

/// Next allowed pickup request time: `now + Mathf.Max(0.05f, pickupRequestInterval)`.
pub fn next_pickup_request_time(now_unscaled: f32) -> f32 {
    now_unscaled + DROP_PICKUP_REQUEST_INTERVAL.max(0.05)
}

/// Why a server pickup was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickupReject {
    PickupBlockedUntilRespawn,
    NotPickable,
    TooFar,
    InventoryFull,
}

/// `WorldDropManagerNet.ServerTryPickup`. `try_add` is `PlayerInventoryNet.ServerTryAdd(...)` (returns whether
/// everything fitted). On success the drop is destroyed by the caller; on failure the reservation is released.
pub fn server_try_pickup(
    drop: &mut DropEntity,
    player_pos: [f32; 3],
    pickup_blocked_until_respawn: bool,
    try_add: &mut dyn FnMut(&DropEntity) -> bool,
) -> Result<(), PickupReject> {
    if pickup_blocked_until_respawn {
        return Err(PickupReject::PickupBlockedUntilRespawn);
    }
    if !drop.try_begin_pickup_reservation() {
        return Err(PickupReject::NotPickable);
    }
    let d = [drop.pos[0] - player_pos[0], drop.pos[1] - player_pos[1], drop.pos[2] - player_pos[2]];
    let sqr = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
    if sqr > SERVER_PICKUP_MAX_SQR_DISTANCE {
        drop.release_pickup_reservation();
        return Err(PickupReject::TooFar);
    }
    if !try_add(drop) {
        drop.release_pickup_reservation();
        return Err(PickupReject::InventoryFull);
    }
    Ok(())
}

/// `CanMergeByData`; returns the stack limit when allowed. `stack_limit_of(index)` = `def.GetStackLimit()` of
/// the item (None when the item is unknown).
pub fn can_merge_by_data(primary: &DropEntity, secondary: &DropEntity, stack_limit_of: &dyn Fn(i32) -> Option<i32>) -> Option<i32> {
    if primary.count <= 0 || secondary.count <= 0 {
        return None;
    }
    if primary.index != secondary.index {
        return None;
    }
    if primary.instance_id != secondary.instance_id {
        return None;
    }
    if primary.instance_id != 0 {
        return None;
    }
    if primary.durability != secondary.durability || primary.max_durability != secondary.max_durability {
        return None;
    }
    let limit = stack_limit_of(primary.index)?.max(1);
    if limit <= 1 {
        return None;
    }
    if primary.count >= limit {
        return None;
    }
    Some(limit)
}

/// Result of a server merge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MergeResult {
    /// Not merged (invalid pair, busy, no space...).
    Rejected,
    /// `transfer` moved, secondary still exists.
    Partial { transfer: i32 },
    /// Secondary fully absorbed (destroyed); primary moved to `merged_pos`.
    Absorbed { transfer: i32, merged_pos: [f32; 3] },
}

/// `ServerTryMergeDrops` (after `TryNormalizeMergePair`: primary = lower netId). Reservation handling included.
pub fn server_try_merge_drops(a: &mut DropEntity, b: &mut DropEntity, stack_limit_of: &dyn Fn(i32) -> Option<i32>) -> MergeResult {
    if a.net_id == 0 || b.net_id == 0 || a.net_id == b.net_id {
        return MergeResult::Rejected;
    }
    let (primary, secondary) = if a.net_id < b.net_id { (a, b) } else { (b, a) };

    if !primary.can_participate_in_merge() || !secondary.can_participate_in_merge() {
        return MergeResult::Rejected;
    }
    if can_merge_by_data(primary, secondary, stack_limit_of).is_none() {
        return MergeResult::Rejected;
    }
    if !primary.try_begin_merge_reservation() {
        return MergeResult::Rejected;
    }
    if !secondary.try_begin_merge_reservation() {
        primary.release_merge_reservation();
        return MergeResult::Rejected;
    }
    let limit = match can_merge_by_data(primary, secondary, stack_limit_of) {
        Some(l) => l,
        None => {
            secondary.release_merge_reservation();
            primary.release_merge_reservation();
            return MergeResult::Rejected;
        }
    };
    let free_space = limit - primary.count;
    if free_space <= 0 {
        secondary.release_merge_reservation();
        primary.release_merge_reservation();
        return MergeResult::Rejected;
    }
    let transfer = free_space.min(secondary.count);
    if transfer <= 0 {
        secondary.release_merge_reservation();
        primary.release_merge_reservation();
        return MergeResult::Rejected;
    }
    primary.count += transfer;
    secondary.count -= transfer;
    if secondary.count > 0 {
        secondary.release_merge_reservation();
        primary.release_merge_reservation();
        return MergeResult::Partial { transfer };
    }
    let merged = [
        (primary.pos[0] + secondary.pos[0]) * 0.5,
        (primary.pos[1] + secondary.pos[1]) * 0.5,
        (primary.pos[2] + secondary.pos[2]) * 0.5,
    ];
    primary.pos = merged;
    // secondary is destroyed by the caller (its reservation is intentionally not released in C#)
    primary.release_merge_reservation();
    MergeResult::Absorbed { transfer, merged_pos: merged }
}

/// `WorldDropNet.TryRequestMerge` gating: only the drop with the lower netId initiates a merge.
pub fn merge_initiator_allowed(self_net_id: u32, other_net_id: u32) -> bool {
    !(self_net_id >= other_net_id)
}

/// `BuildMergePairKey`.
pub fn build_merge_pair_key(lower_net_id: u32, higher_net_id: u32) -> u64 {
    ((lower_net_id as u64) << 32) | higher_net_id as u64
}

/// Singleplayer `DropDataScript.MergeWith(neighbour)` rules. `stack_cap` = `dropData.item.GetStackLimit()`,
/// `is_tool` = item class Tool. Mutates the stacks and returns whether the neighbour was fully absorbed.
/// Returns `None` if the merge is not allowed at all.
pub fn sp_merge_with(
    this_count: &mut i32,
    this_item: i32,
    this_instance: u64,
    this_is_tool: bool,
    stack_cap: i32,
    other_count: &mut i32,
    other_item: i32,
    other_instance: u64,
    other_is_tool: bool,
    other_picked_up: bool,
) -> Option<bool> {
    if other_picked_up {
        return None;
    }
    if other_item != this_item {
        return None;
    }
    if this_instance != 0 || other_instance != 0 {
        return None;
    }
    if this_is_tool || other_is_tool {
        return None;
    }
    let sum = *this_count + *other_count;
    if sum <= stack_cap {
        *other_count = 0;
        *this_count = sum;
        return Some(true);
    }
    let can_take = stack_cap - *this_count;
    if can_take <= 0 {
        return None;
    }
    *other_count -= can_take;
    *this_count += can_take;
    Some(*other_count <= 0)
}

/// Singleplayer drop pickup tie-break (`TryPickup`): merge only if `this.GetEntityId() > neighbour.GetEntityId()`.
pub fn sp_merge_allowed_by_entity_id(this_entity_id: i64, neighbour_entity_id: i64) -> bool {
    this_entity_id > neighbour_entity_id
}

/// `DropDataScript.PickupCount(want)`: returns `(ok, taken, depleted)`.
pub fn sp_pickup_count(count: &mut i32, want: i32, picked_up: bool) -> (bool, i32, bool) {
    if picked_up || *count <= 0 {
        return (false, 0, false);
    }
    let take = want.min(*count);
    if take <= 0 {
        return (false, 0, false);
    }
    *count -= take;
    (true, take, *count <= 0)
}

/// `StackMaterial`: atlas X offset by stack size (`count < 2` -> base, else base + 1).
pub fn stack_atlas_x(base_x: i32, count: i32) -> i32 {
    if count < 2 {
        base_x
    } else {
        base_x + 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_tables_match_block_database() {
        let g = block_drop_items(b::GRASS).unwrap();
        assert_eq!(g.len(), 2);
        assert_eq!(g[0], RandomDrop::range(2, 6, 8));
        assert_eq!(g[1], RandomDrop::range(42, 1, 2));
        assert_eq!(block_tilled_drop_items(b::GRASS).unwrap(), &[RandomDrop::range(42, 1, 2)]);
        assert_eq!(block_drop_items(b::STONE).unwrap(), &[RandomDrop::range(22, 6, 10)]);
        assert_eq!(block_drop_items(b::BRICK_BLOCK).unwrap(), &[RandomDrop::count(281, 6)]);
        assert_eq!(block_drop_items(b::QUARTZ_BRICKS).unwrap(), &[RandomDrop::count(882, 6)]);
        assert!(block_drop_items(b::BUBBLE_ICE).is_none());
        assert!(block_drop_items(b::AIR).is_none());
        let ff = block_drop_items(b::FOREST_FLOOR).unwrap();
        assert_eq!(ff.len(), 3);
        assert_eq!(ff[1], RandomDrop::range(82, 0, 2));
        assert_eq!(block_tilled_drop_items(b::FOREST_FLOOR).unwrap().len(), 2);
        assert!(block_tilled_drop_items(b::DIRT).is_none());
        // swapped ctor
        assert_eq!(RandomDrop::range(1, 5, 2).min_drop, 2);
    }

    #[test]
    fn splitmix_known_values() {
        // SplitMix64 reference: first output for seed 0 is 0xE220A8397B1DCDAF
        assert_eq!(splitmix64(0), 0xE220A8397B1DCDAF);
        assert_eq!(splitmix64(0x9E3779B97F4A7C15), splitmix64(0x9E3779B97F4A7C15));
    }

    #[test]
    fn hash64_and_context() {
        assert_eq!(hash64_mix(0, 0), 0x9e3779b97f4a7c15);
        // FNV style mixing is deterministic and sensitive to every argument
        let a = make_drop_context(42, [0, 0, 0], [1, 2, 3], 3, 22, 0);
        let b2 = make_drop_context(42, [0, 0, 0], [1, 2, 3], 3, 22, 1);
        assert_ne!(a, b2);
        // hand computed first step: h = (1469598103934665603 ^ 42) * 1099511628211
        let mut h: u64 = 1469598103934665603;
        h ^= 42;
        h = h.wrapping_mul(1099511628211);
        let mut h2: u64 = 1469598103934665603;
        h2 ^= 42u64;
        h2 = h2.wrapping_mul(1099511628211);
        assert_eq!(h, h2);
    }

    #[test]
    fn deterministic_count_ranges_and_fallback() {
        let stone = RandomDrop::range(22, 6, 10);
        for ctx in 0..200u64 {
            let c = stone.deterministic_count(ctx.wrapping_mul(0x9E3779B97F4A7C15), None);
            assert!((6..=10).contains(&c));
        }
        // fallback formula: min + splitmix64(ctx) % span
        assert_eq!(stone.deterministic_count(7, None), 6 + (splitmix64(7) % 5) as i32);
        // fixed counts never touch the RNG
        let fixed = RandomDrop::count(281, 6);
        assert_eq!(fixed.deterministic_count(1, None), 6);
        let mut rng = DeterministicRng::new(1);
        let before = rng.clone().range_inclusive(0, 1_000_000);
        assert_eq!(fixed.deterministic_count(1, Some(&mut rng)), 6);
        assert_eq!(rng.range_inclusive(0, 1_000_000), before);
        // with rng it consumes state
        let mut rng2 = DeterministicRng::new(1);
        let v = stone.deterministic_count(9, Some(&mut rng2));
        assert!((6..=10).contains(&v));
        // zero-range after min>max swap
        let weird = RandomDrop { item: 1, min_drop: 9, max_drop: 3, chance: 1.0 };
        assert!((3..=9).contains(&weird.deterministic_count(5, None)));
    }

    #[test]
    fn rng_init_and_sequence() {
        let r = DeterministicRng::new(0);
        assert_eq!(r.state, 1442695040888963407);
        let mut r = DeterministicRng::new(123);
        let a = r.range_inclusive(0, 9999);
        let b2 = r.range_inclusive(0, 9999);
        let mut r2 = DeterministicRng::new(123);
        assert_eq!(a, r2.range_inclusive(0, 9999));
        assert_eq!(b2, r2.range_inclusive(0, 9999));
        assert_eq!(r.range_inclusive(5, 5), 5);
        assert_eq!(r.range_inclusive(7, 3), 7);
    }

    #[test]
    fn chance_roll() {
        let rd = RandomDrop { item: 1, min_drop: 1, max_drop: 1, chance: 0.5 };
        let mut rng = DeterministicRng::new(5);
        let mut zeros = 0;
        for _ in 0..1000 {
            if rd.get_count(Some(&mut rng), &mut || 0.0) == 0 {
                zeros += 1;
            }
        }
        assert!(zeros > 400 && zeros < 600);
        // chance 0 means always
        let always = RandomDrop { item: 1, min_drop: 2, max_drop: 2, chance: 0.0 };
        assert_eq!(always.get_count(None, &mut || 0.0), 2);
        // no manager: GetCount returns minDrop
        let r = RandomDrop::range(1, 3, 9);
        assert_eq!(r.get_count(None, &mut || 0.0), 3);
    }

    #[test]
    fn jitter_and_block_drop_generation() {
        let j = make_drop_jitter(0);
        assert!((j[0] + 0.12).abs() < 1e-6 && (j[2] + 0.12).abs() < 1e-6 && j[1] == 0.15);
        let j = make_drop_jitter(1023 | (1023 << 10));
        assert!((j[0] - 0.12).abs() < 1e-6 && (j[2] - 0.12).abs() < 1e-6);
        let d = generate_block_drops(777, [2, 0, -1], [4, 60, 9], b::GRASS, false, None);
        assert_eq!(d.len(), 2);
        assert_eq!(d[0].item, 2);
        assert!((6..=8).contains(&d[0].count));
        assert!((1..=2).contains(&d[1].count));
        // origin = block centre (+0.5), y = 60 + 0.75 + 0.15, jitter within +-0.12
        assert!((d[0].origin[0] - (2.0 * 16.0 + 4.0 + 0.5)).abs() <= 0.12 + 1e-5);
        assert!((d[0].origin[1] - 60.9).abs() < 1e-4);
        assert!((d[0].origin[2] - (-16.0 + 9.0 + 0.5)).abs() <= 0.12 + 1e-5);
        // deterministic
        assert_eq!(d, generate_block_drops(777, [2, 0, -1], [4, 60, 9], b::GRASS, false, None));
        // bubble ice drops nothing
        assert!(generate_block_drops(1, [0, 0, 0], [0, 0, 0], b::BUBBLE_ICE, false, None).is_empty());
    }

    #[test]
    fn launch_utility() {
        // net manager prefab: min 1.25 > max 1 -> clamped, constant force 1.25
        for k in [1u64, 99, 123456789] {
            assert_eq!(build_force(k, NET_SPAWN_LAUNCH_SPEED_MIN, NET_SPAWN_LAUNCH_SPEED_MAX), 1.25);
        }
        let f = build_force(5, 3.25, 4.0);
        assert!((3.25..=4.0).contains(&f));
        let d = build_direction(42, [0.0, 0.0, 0.0]);
        let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        assert!((len - 1.0).abs() < 1e-5);
        assert!(d[1] > 0.5); // mostly upward
        assert_eq!(build_direction(42, [0.0, 0.0, 0.0]), d);
        let d2 = build_direction(42, [1.0, 0.0, 0.0]);
        assert!(d2[0] > 0.5);
        assert!(hash01(1) >= 0.0 && hash01(1) <= 1.0);
        assert_eq!(build_fallback_key([0.0; 3], 0, 0, 0, 0), {
            let mut h: u64 = 1469598103934665603;
            for _ in 0..7 {
                h ^= 0;
                h = h.wrapping_mul(1099511628211);
            }
            h
        });
    }

    #[test]
    fn net_spawn_plan_block_drop_flies_up_at_throw_speed() {
        let p = plan_net_spawn(77, true, 22, 8, 0, 0, 0, [1.0, 2.0, 3.0], [0.0, 1.0, 0.0], -1.0, 1_000_000);
        assert_eq!(p.dir, [0.0, 1.0, 0.0]);
        assert_eq!(p.speed, 2.0);
        assert_eq!(p.velocity, [0.0, 2.0, 0.0]);
        assert_eq!(p.expire_at_utc_ms, 1_000_000 + 600_000);
        let p2 = plan_net_spawn(0, false, 22, 8, 0, 0, 0, [1.0, 2.0, 3.0], [0.0, 0.0, 0.0], -1.0, 5);
        assert_eq!(p2.speed, 1.25);
        assert_eq!(p2.expire_at_utc_ms, 0);
        let p3 = plan_net_spawn(1, true, 1, 1, 0, 0, 0, [0.0; 3], [0.0, 0.0, 2.0], 7.0, 0);
        assert_eq!(p3.speed, 7.0);
        assert_eq!(p3.dir, [0.0, 0.0, 1.0]);
    }

    #[test]
    fn pickup_rules() {
        let mut d = DropEntity::new(10, 1, 22, 5, [0.0, 0.0, 0.0], 0);
        assert!(!d.can_be_picked_up());
        d.tick(0.74);
        assert!(!d.can_be_picked_up());
        d.tick(0.02);
        assert!(d.can_be_picked_up());
        // too far (3 m limit)
        assert_eq!(server_try_pickup(&mut d, [3.01, 0.0, 0.0], false, &mut |_| true), Err(PickupReject::TooFar));
        assert!(d.can_be_picked_up()); // reservation released
        assert_eq!(server_try_pickup(&mut d, [0.0, 0.0, 0.0], true, &mut |_| true), Err(PickupReject::PickupBlockedUntilRespawn));
        assert_eq!(server_try_pickup(&mut d, [1.0, 0.0, 0.0], false, &mut |_| false), Err(PickupReject::InventoryFull));
        assert!(d.can_be_picked_up());
        assert_eq!(server_try_pickup(&mut d, [3.0, 0.0, 0.0], false, &mut |_| true), Ok(()));
        assert!(!d.can_be_picked_up()); // reserved
        assert!((DROP_PICKUP_TRIGGER_RADIUS_WORLD - 0.625).abs() < 1e-6);
        assert_eq!(next_pickup_request_time(1.0), 1.2);
    }

    #[test]
    fn merge_rules() {
        let limit = |idx: i32| if idx == 22 { Some(64) } else { Some(1) };
        let mut a = DropEntity::new(5, 1, 22, 60, [0.0, 0.0, 0.0], 0);
        let mut b2 = DropEntity::new(9, 2, 22, 10, [2.0, 0.0, 0.0], 0);
        a.tick(1.0);
        b2.tick(1.0);
        // partial: 4 free slots
        assert_eq!(server_try_merge_drops(&mut a, &mut b2, &limit), MergeResult::Partial { transfer: 4 });
        assert_eq!((a.count, b2.count), (64, 6));
        // primary full -> reject
        assert_eq!(server_try_merge_drops(&mut a, &mut b2, &limit), MergeResult::Rejected);
        // absorb
        let mut c = DropEntity::new(3, 3, 22, 10, [0.0; 3], 0);
        let mut d = DropEntity::new(4, 4, 22, 5, [4.0, 0.0, 0.0], 0);
        c.tick(1.0);
        d.tick(1.0);
        assert_eq!(server_try_merge_drops(&mut d, &mut c, &limit), MergeResult::Absorbed { transfer: 5, merged_pos: [2.0, 0.0, 0.0] });
        assert_eq!(c.count, 15); // c has the lower netId -> primary
        // non stackable (limit 1)
        let mut e = DropEntity::new(6, 6, 5, 1, [0.0; 3], 0);
        let mut f = DropEntity::new(7, 7, 5, 1, [0.0; 3], 0);
        e.tick(1.0);
        f.tick(1.0);
        assert_eq!(server_try_merge_drops(&mut e, &mut f, &limit), MergeResult::Rejected);
        assert!(merge_initiator_allowed(1, 2));
        assert!(!merge_initiator_allowed(2, 2));
        assert_eq!(build_merge_pair_key(1, 2), (1u64 << 32) | 2);
    }

    #[test]
    fn sp_ids_and_merge() {
        let mut m = SpDropManager::new(1234);
        let id1 = m.next_id([1.0, 2.0, 3.0], 22, 5, false);
        let id2 = m.next_id([1.0, 2.0, 3.0], 22, 5, false);
        assert_ne!(id1, id2); // sequence mixed in
        let mut m2 = SpDropManager::new(1234);
        assert_eq!(m2.next_id([1.0, 2.0, 3.0], 22, 5, false), id1);
        let r = m.spawn_drop(22, 3, [0.0; 3]);
        assert!(r.thrown && r.ttl == 480.0 && r.force >= 3.25 && r.force <= 4.0);
        // merge
        let (mut a, mut b2) = (30, 10);
        assert_eq!(sp_merge_with(&mut a, 22, 0, false, 64, &mut b2, 22, 0, false, false), Some(true));
        assert_eq!((a, b2), (40, 0));
        let (mut a, mut b2) = (60, 10);
        assert_eq!(sp_merge_with(&mut a, 22, 0, false, 64, &mut b2, 22, 0, false, false), Some(false));
        assert_eq!((a, b2), (64, 6));
        let (mut a, mut b2) = (1, 1);
        assert_eq!(sp_merge_with(&mut a, 22, 5, false, 64, &mut b2, 22, 0, false, false), None);
        assert_eq!(hash64_from_vector3([0.0, 0.0, 0.0]), {
            let mut h: u64 = 1469598103934665603;
            for _ in 0..3 {
                h = hash64_mix(h, 0);
            }
            h
        });
    }

    #[test]
    fn lifetime_and_constants() {
        let mut d = DropEntity::new(1, 1, 22, 1, [0.0, -100.5, 0.0], 10_000);
        assert!(d.is_below_world());
        assert!(!d.is_expired(9_999));
        assert!(d.is_expired(10_000));
        assert_eq!(d.expiry_poll_sleep(9_999), 0.2);
        assert_eq!(d.expiry_poll_sleep(0), 2.0);
        d.pos[1] = -100.0;
        assert!(!d.is_below_world());
        assert_eq!(NET_LIFE_TIME_SECONDS, 600.0);
        assert_eq!(SP_LIFE_TIME_SECONDS, 480.0);
        assert_eq!(SERVER_PICKUP_MAX_SQR_DISTANCE, 9.0);
        let (ok, taken, depleted) = (|| {
            let mut c = 5;
            sp_pickup_count(&mut c, 7, false)
        })();
        assert!(ok && taken == 5 && depleted);
        assert_eq!(stack_atlas_x(10, 1), 10);
        assert_eq!(stack_atlas_x(10, 2), 11);
    }
}
