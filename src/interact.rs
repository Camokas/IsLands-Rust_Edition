//! Block interaction rules (pure logic port).
//!
//! Sources (C#):
//! * `Gameplay/BlockInteractions/BlockInteraction.cs` (break / place / till decision logic, timings)
//! * `Gameplay/BlockInteractions/PlayerBuildNet.cs` (entity placement validation)
//! * `Core/Network/WorldBlockSync.cs` (server side block edit handling: validation, drops, bookkeeping)
//! * `Core/Network/BuildPlacementValidator.cs`, `Core/Network/BuildRejectReason.cs`
//! * `Systems/World/StructureSupportRules.cs` (+ `TorchScript.TryGetSupportBlockForFace`)
//!
//! Skipped on purpose: rendering, particles, sound, Mirror networking, raycasting (the caller supplies the
//! hit point / normal), UI focus checks, entity-specific interactions (campfire, oven, fertilizer...).
//!
//! Numeric note: all f32 maths keep the C# operation order.

use crate::blocks as b;
use crate::drops;

// ---------------------------------------------------------------------------------------------
// Constants (BlockInteraction serialized values come from PlayerNetworkPrefab.prefab, not from the
// C# field initializers)
// ---------------------------------------------------------------------------------------------

pub const CHUNK_WIDTH: i32 = 16;
pub const CHUNK_HEIGHT: i32 = 256;
pub const CHUNK_DEPTH: i32 = 16;

/// `maxDistanceFromPlayer` (prefab: 6).
pub const MAX_DISTANCE_FROM_PLAYER: f32 = 6.0;
/// `rayLength` (prefab: 50).
pub const RAY_LENGTH: f32 = 50.0;
/// `speedOfDamageBlock` prefab value (C# initializer is 0.1, prefab overrides with 0.5). This is only the
/// starting value; `PlayerController` calls `SetSpeedDamage` with speedDamageInSurvival/Creative.
pub const SPEED_OF_DAMAGE_BLOCK_PREFAB: f32 = 0.5;
/// `attackCooldownSeconds` (prefab 0.5, `[Min(0.05)]`).
pub const ATTACK_COOLDOWN_SECONDS: f32 = 0.5;
/// `speedOfPlaceBlock` (prefab: 0.35; C# initializer 0.1).
pub const SPEED_OF_PLACE_BLOCK: f32 = 0.35;
/// `PlacementAckTimeoutSec`.
pub const PLACEMENT_ACK_TIMEOUT_SEC: f32 = 1.5;
/// `UiResolveInterval`.
pub const UI_RESOLVE_INTERVAL: f32 = 0.5;
/// `EntityPickMargin` in `TryGetTargetPoint`.
pub const ENTITY_PICK_MARGIN: f32 = 0.35;
/// Entity score bonus in `TryGetTargetPoint`.
pub const ENTITY_PICK_SCORE_BONUS: f32 = 0.15;
/// Penalty multiplier of the normal term in the raycast score.
pub const NORMAL_PENALTY_FACTOR: f32 = 0.05;
/// The hit point is pushed this far into the block for non-entity hits (`point -= hit.normal * 0.02f`).
pub const HIT_POINT_INSET: f32 = 0.02;

/// BuildValidationSettings.asset
pub const PENETRATION_EPSILON_METERS: f32 = 0.001;
/// BuildValidationSettings.asset `placementCollisionMask` (all layers).
pub const PLACEMENT_COLLISION_MASK: u32 = 4294967295;
/// BuildPlacementValidator buffers.
pub const INITIAL_OVERLAP_CAPACITY: usize = 64;
pub const OVERFLOW_OVERLAP_CAPACITY: usize = 128;

/// Player CapsuleCollider (from `ref/player.txt`): center (0,1,0), radius 0.4, height 2.
pub const PLAYER_CAPSULE_CENTER_Y: f32 = 1.0;
pub const PLAYER_CAPSULE_RADIUS: f32 = 0.4;
pub const PLAYER_CAPSULE_HEIGHT: f32 = 2.0;

/// `PlayerController.blockPosition` is never assigned by code; the prefab serialises (2, 49, -40) and
/// `TryPlaceBlock` compares the place point against it (faithful quirk).
pub const PLAYER_BLOCK_POSITION_PREFAB: [i32; 3] = [2, 49, -40];

// ---------------------------------------------------------------------------------------------
// Tools (ToolsDataBase)  // TODO unify with items module
// ---------------------------------------------------------------------------------------------

/// `ToolsDataBase.ToolType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(i32)]
pub enum ToolType {
    None = -1,
    Hand = 0,
    Pickaxe = 1,
    Axe = 2,
    Shovel = 3,
}

/// `ToolsDataBase.Tool`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tool {
    Hand,
    StoneAxe,
    StonePickaxe,
    StoneShovel,
    IronAxe,
    IronPickaxe,
    IronShovel,
}

impl Tool {
    pub fn tool_type(self) -> ToolType {
        match self {
            Tool::Hand => ToolType::Hand,
            Tool::StoneAxe | Tool::IronAxe => ToolType::Axe,
            Tool::StonePickaxe | Tool::IronPickaxe => ToolType::Pickaxe,
            Tool::StoneShovel | Tool::IronShovel => ToolType::Shovel,
        }
    }

    /// `ToolsDataBase.GetAbility(Tool)` (`ExtractableAbility`).
    pub fn ability(self) -> f32 {
        match self {
            Tool::Hand => 1.0,
            Tool::StoneAxe => 6.0,
            Tool::StonePickaxe => 4.0,
            Tool::StoneShovel => 2.5,
            Tool::IronAxe => 12.0,
            Tool::IronPickaxe => 8.0,
            Tool::IronShovel => 5.0,
        }
    }
}

/// `ToolsDataBase.GetAbility(ToolType)`: first definition (insertion order) of that type, else 1.
pub fn ability_for_tool_type(t: ToolType) -> f32 {
    match t {
        ToolType::Hand => 1.0,
        ToolType::Axe => 6.0,
        ToolType::Pickaxe => 4.0,
        ToolType::Shovel => 2.5,
        ToolType::None => 1.0,
    }
}

// ---------------------------------------------------------------------------------------------
// Block data  // TODO unify with items module
// ---------------------------------------------------------------------------------------------

/// `BlockDefinition.Hardness` for each block id (0..=20). Unknown ids return 0.
pub fn block_hardness(block: u8) -> i32 {
    match block {
        b::AIR => 0,
        b::GRASS => 6,
        b::DIRT => 4,
        b::STONE => 15,
        b::FOREST_FLOOR => 8,
        b::OAK_BOARDS => 10,
        b::SAND => 2,
        b::CLAY => 6,
        b::BRICK_BLOCK => 16,
        b::BIRCH_BOARDS => 10,
        b::TAIGA_GRASS => 10,
        b::PINE_BOARDS => 10,
        b::TILLED_DIRT => 3,
        b::FROZEN_DIRT => 6,
        b::FROZEN_STONE => 12,
        b::FROZEN_GRASS => 12,
        b::BUBBLE_ICE => 1,
        b::SEQUOIA_BOARDS => 16,
        b::ROWAN_BOARDS => 12,
        b::SEA_BUCHTHORN_BOARDS => 10,
        b::QUARTZ_BRICKS => 8,
        _ => 0,
    }
}

/// `BlockDefinition.MaxStack` (block definition stack size, not the item stack limit).
pub fn block_max_stack(block: u8) -> i32 {
    match block {
        b::AIR => 0,
        b::GRASS | b::CLAY => 16,
        b::FOREST_FLOOR => 24,
        _ => 32,
    }
}

/// `BlockDefinition.TilledVariant` (`BlockType.None` is returned as `None`).
pub fn tilled_variant(block: u8) -> Option<u8> {
    match block {
        b::GRASS => Some(b::DIRT),
        b::DIRT => Some(b::TILLED_DIRT),
        b::FOREST_FLOOR => Some(b::DIRT),
        b::TAIGA_GRASS => Some(b::DIRT),
        b::FROZEN_GRASS => Some(b::FROZEN_DIRT),
        _ => None,
    }
}

const HAND_SHOVEL: &[ToolType] = &[ToolType::Hand, ToolType::Shovel];
const HAND_AXE: &[ToolType] = &[ToolType::Hand, ToolType::Axe];
const PICKAXE: &[ToolType] = &[ToolType::Pickaxe];
const ALL_TOOLS: &[ToolType] = &[ToolType::Hand, ToolType::Pickaxe, ToolType::Shovel, ToolType::Axe];

/// Tools listed by the item definitions whose `ApproppriateBlock` contains `block` (union is identical
/// for every definition of the same block). `None` = no definition lists tools (no requirement).
fn tool_requirement(block: u8) -> Option<&'static [ToolType]> {
    match block {
        b::GRASS | b::DIRT | b::FOREST_FLOOR | b::SAND | b::CLAY | b::TAIGA_GRASS | b::FROZEN_DIRT | b::FROZEN_GRASS => {
            Some(HAND_SHOVEL)
        }
        b::OAK_BOARDS | b::BIRCH_BOARDS | b::PINE_BOARDS | b::SEQUOIA_BOARDS | b::ROWAN_BOARDS | b::SEA_BUCHTHORN_BOARDS => {
            Some(HAND_AXE)
        }
        b::STONE | b::BRICK_BLOCK | b::FROZEN_STONE | b::QUARTZ_BRICKS => Some(PICKAXE),
        b::BUBBLE_ICE => Some(ALL_TOOLS),
        _ => None,
    }
}

/// `ItemsDataBase.IsToolAllowedFor(blockType, tool)`.
pub fn is_tool_allowed_for(block: u8, tool: ToolType) -> bool {
    match tool_requirement(block) {
        None => true,
        Some(list) => list.contains(&tool),
    }
}

// ---------------------------------------------------------------------------------------------
// Vector helpers
// ---------------------------------------------------------------------------------------------

#[inline]
fn floor_to_int(v: f32) -> i32 {
    v.floor() as i32
}

/// Unity `Mathf.RoundToInt` (banker's rounding).
#[inline]
pub fn round_to_int(v: f32) -> i32 {
    v.round_ties_even() as i32
}

#[inline]
fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    (dx * dx + dy * dy + dz * dz).sqrt()
}

/// `ChunkManager.WorldToChunkCoord`.
pub fn world_to_chunk_coord(pos: [f32; 3]) -> [i32; 3] {
    let x = floor_to_int(pos[0] / CHUNK_WIDTH as f32);
    let z = floor_to_int(pos[2] / CHUNK_DEPTH as f32);
    [x, 0, z]
}

/// `ChunkManager.WorldToLocalBlockPosition` without the chunk lookup. Returns `(chunk, local)` and whether
/// local is inside the chunk bounds (the C# method returns false but still fills the out params when the
/// local position is out of range, e.g. y >= 256 or y < 0).
pub fn world_to_local_block_position(world: [f32; 3]) -> ([i32; 3], [i32; 3], bool) {
    let cc = world_to_chunk_coord(world);
    let lx = world[0] - (cc[0] * CHUNK_WIDTH) as f32;
    let ly = world[1] - 0.0;
    let lz = world[2] - (cc[2] * CHUNK_DEPTH) as f32;
    let local = [floor_to_int(lx), floor_to_int(ly), floor_to_int(lz)];
    let ok = (local[0] as u32) < CHUNK_WIDTH as u32 && (local[1] as u32) < CHUNK_HEIGHT as u32 && (local[2] as u32) < CHUNK_DEPTH as u32;
    (cc, local, ok)
}

/// World block coordinate of a chunk-local position (`cx*Width + lx`, `cy*Height + ly`, `cz*Depth + lz`).
pub fn chunk_local_to_world(chunk: [i32; 3], local: [i32; 3]) -> [i32; 3] {
    [
        chunk[0] * CHUNK_WIDTH + local[0],
        chunk[1] * CHUNK_HEIGHT + local[1],
        chunk[2] * CHUNK_DEPTH + local[2],
    ]
}

// ---------------------------------------------------------------------------------------------
// BuildRejectReason / validator
// ---------------------------------------------------------------------------------------------

/// `BuildRejectReason`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum BuildRejectReason {
    None = 0,
    TargetNotAir = 1,
    OutOfBounds = 2,
    OverlapsRigidbody = 3,
    OverlapsProtectedStructure = 4,
    InvalidPrefab = 5,
    ChunkNotLoaded = 6,
    Unknown = 7,
}

/// Read access to chunk data. `None` = chunk is not loaded.
pub trait BlockWorld {
    /// `ChunkManager.GetChunkData(chunk).GetBlock(local)`; `None` when the chunk is not loaded.
    fn get_block(&self, chunk: [i32; 3], local: [i32; 3]) -> Option<u8>;
}

/// `Mathf.Max(0, settings.penetrationEpsilonMeters)` with default 0.001 when no settings asset is bound.
pub fn safe_epsilon(settings_epsilon: Option<f32>) -> f32 {
    match settings_epsilon {
        None => 0.001,
        Some(e) => e.max(0.0),
    }
}

/// An axis-aligned or rotated box handed to the physics overlap callback (`Physics.OverlapBoxNonAlloc`).
#[derive(Clone, Copy, Debug)]
pub struct OverlapBox {
    pub center: [f32; 3],
    pub half_extents: [f32; 3],
    /// Quaternion (x, y, z, w).
    pub rotation: [f32; 4],
}

/// `BuildPlacementValidator.CanPlaceBlock`.
///
/// `overlaps` replaces `HasBlockingRigidbodyOverlap` (returns true if a non-trigger, enabled collider
/// overlaps the box). Use [`player_capsule_overlaps_box`] for the player collider.
pub fn can_place_block(
    world: &dyn BlockWorld,
    chunk_coord: [i32; 3],
    local_pos: [i32; 3],
    epsilon: f32,
    overlaps: &mut dyn FnMut(&OverlapBox) -> bool,
) -> Result<(), BuildRejectReason> {
    if (local_pos[0] as u32) >= CHUNK_WIDTH as u32
        || (local_pos[1] as u32) >= CHUNK_HEIGHT as u32
        || (local_pos[2] as u32) >= CHUNK_DEPTH as u32
    {
        return Err(BuildRejectReason::OutOfBounds);
    }

    let current = match world.get_block(chunk_coord, local_pos) {
        None => return Err(BuildRejectReason::ChunkNotLoaded),
        Some(c) => c,
    };
    if current != b::AIR {
        return Err(BuildRejectReason::TargetNotAir);
    }

    let wx = chunk_coord[0] * CHUNK_WIDTH + local_pos[0];
    let wy = chunk_coord[1] * CHUNK_HEIGHT + local_pos[1];
    let wz = chunk_coord[2] * CHUNK_DEPTH + local_pos[2];

    let center = [wx as f32 + 0.5, wy as f32 + 0.5, wz as f32 + 0.5];
    let e = (0.5f32 - epsilon).max(0.001);
    let bx = OverlapBox { center, half_extents: [e, e, e], rotation: [0.0, 0.0, 0.0, 1.0] };
    if overlaps(&bx) {
        return Err(BuildRejectReason::OverlapsRigidbody);
    }
    Ok(())
}

/// Footprint of a placed-structure prefab (union of its enabled non-trigger collider bounds in root space).
#[derive(Clone, Copy, Debug)]
pub struct Footprint {
    pub local_center: [f32; 3],
    pub local_extents: [f32; 3],
    pub valid: bool,
}

/// `Quaternion * Vector3` (Unity).
pub fn quat_rotate(q: [f32; 4], v: [f32; 3]) -> [f32; 3] {
    let x = q[0] * 2.0;
    let y = q[1] * 2.0;
    let z = q[2] * 2.0;
    let xx = q[0] * x;
    let yy = q[1] * y;
    let zz = q[2] * z;
    let xy = q[0] * y;
    let xz = q[0] * z;
    let yz = q[1] * z;
    let wx = q[3] * x;
    let wy = q[3] * y;
    let wz = q[3] * z;
    [
        (1.0 - (yy + zz)) * v[0] + (xy - wz) * v[1] + (xz + wy) * v[2],
        (xy + wz) * v[0] + (1.0 - (xx + zz)) * v[1] + (yz - wx) * v[2],
        (xz - wy) * v[0] + (yz + wx) * v[1] + (1.0 - (xx + yy)) * v[2],
    ]
}

/// `Quaternion.LookRotation(forward, Vector3.up)` for a horizontal forward vector (as built in
/// `TryPlaceBlock`: `forward = (transform.forward.x, 0, transform.forward.z)`, zero -> `Vector3.forward`).
pub fn look_rotation_horizontal(forward_x: f32, forward_z: f32) -> [f32; 4] {
    let mut fx = forward_x;
    let mut fz = forward_z;
    if fx == 0.0 && fz == 0.0 {
        fz = 1.0;
    } else {
        let mag = (fx * fx + fz * fz).sqrt();
        if mag > 1e-5 {
            fx /= mag;
            fz /= mag;
        } else {
            fx = 0.0;
            fz = 0.0;
        }
    }
    // yaw angle about +Y so that rotation * (0,0,1) == forward
    let yaw = fx.atan2(fz);
    let half = yaw * 0.5;
    [0.0, half.sin(), 0.0, half.cos()]
}

/// `BuildPlacementValidator.CanPlaceEntity`.
///
/// `footprint` is `None` when the entity id is unknown / its prefab has no usable collider
/// (-> `InvalidPrefab`). `chunk_loaded` is whether `GetChunkData(WorldToChunkCoord(pos))` exists.
pub fn can_place_entity(
    entity_id_non_empty: bool,
    footprint: Option<Footprint>,
    chunk_loaded: bool,
    pos: [f32; 3],
    rot: [f32; 4],
    epsilon: f32,
    overlaps: &mut dyn FnMut(&OverlapBox) -> bool,
) -> Result<(), BuildRejectReason> {
    if !entity_id_non_empty {
        return Err(BuildRejectReason::InvalidPrefab);
    }
    let fp = match footprint {
        Some(f) if f.valid => f,
        _ => return Err(BuildRejectReason::InvalidPrefab),
    };
    if !chunk_loaded {
        return Err(BuildRejectReason::ChunkNotLoaded);
    }
    let world_extents = [
        (fp.local_extents[0] - epsilon).max(0.001),
        (fp.local_extents[1] - epsilon).max(0.001),
        (fp.local_extents[2] - epsilon).max(0.001),
    ];
    let rc = quat_rotate(rot, fp.local_center);
    let world_center = [pos[0] + rc[0], pos[1] + rc[1], pos[2] + rc[2]];
    let bx = OverlapBox { center: world_center, half_extents: world_extents, rotation: rot };
    if overlaps(&bx) {
        return Err(BuildRejectReason::OverlapsRigidbody);
    }
    Ok(())
}

/// Overlap test between the player capsule (vertical, feet at `player_pos`) and an axis aligned box
/// (rotation ignored: block placement uses identity rotation). Strict overlap.
pub fn player_capsule_overlaps_box(player_pos: [f32; 3], bx: &OverlapBox) -> bool {
    // capsule segment between the sphere centres
    let y0 = player_pos[1] + PLAYER_CAPSULE_CENTER_Y - PLAYER_CAPSULE_HEIGHT * 0.5 + PLAYER_CAPSULE_RADIUS;
    let y1 = player_pos[1] + PLAYER_CAPSULE_CENTER_Y + PLAYER_CAPSULE_HEIGHT * 0.5 - PLAYER_CAPSULE_RADIUS;
    let gap = |lo: f32, hi: f32, v: f32| -> f32 {
        if v < lo {
            lo - v
        } else if v > hi {
            v - hi
        } else {
            0.0
        }
    };
    let dx = gap(bx.center[0] - bx.half_extents[0], bx.center[0] + bx.half_extents[0], player_pos[0]);
    let dz = gap(bx.center[2] - bx.half_extents[2], bx.center[2] + bx.half_extents[2], player_pos[2]);
    let miny = bx.center[1] - bx.half_extents[1];
    let maxy = bx.center[1] + bx.half_extents[1];
    let dy = if y1 < miny {
        miny - y1
    } else if y0 > maxy {
        y0 - maxy
    } else {
        0.0
    };
    dx * dx + dy * dy + dz * dz < PLAYER_CAPSULE_RADIUS * PLAYER_CAPSULE_RADIUS
}

// ---------------------------------------------------------------------------------------------
// Structure support rules
// ---------------------------------------------------------------------------------------------

/// `StructureSupportFace` (also identical numbering to `TorchPlacementFace`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum StructureSupportFace {
    Up = 0,
    Down = 1,
    East = 2,
    West = 3,
    North = 4,
    South = 5,
}

impl StructureSupportFace {
    pub fn from_u8_clamped(raw: u8) -> Self {
        // PlayerBuildNet.ClampTorchPlacementFace: Mathf.Clamp(rawFace, 0, 5)
        match raw.min(5) {
            0 => StructureSupportFace::Up,
            1 => StructureSupportFace::Down,
            2 => StructureSupportFace::East,
            3 => StructureSupportFace::West,
            4 => StructureSupportFace::North,
            _ => StructureSupportFace::South,
        }
    }
}

/// `StructureSupportSlot`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StructureSupportSlot {
    pub block: [i32; 3],
    pub face: StructureSupportFace,
}

/// `IStructureSupportBreakPolicyProvider` / `StructureSupportBreakPolicy` (serialized defaults: both true).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StructureSupportBreakPolicy {
    pub blocks_support_break_in_survival: bool,
    pub destroy_on_support_break: bool,
}

impl Default for StructureSupportBreakPolicy {
    fn default() -> Self {
        Self { blocks_support_break_in_survival: true, destroy_on_support_break: true }
    }
}

/// Torch policy (`TorchScript`): `BlocksSupportBreakInSurvival => false`, `DestroyOnSupportBreak => true`.
pub const TORCH_SUPPORT_BREAK_POLICY: StructureSupportBreakPolicy =
    StructureSupportBreakPolicy { blocks_support_break_in_survival: false, destroy_on_support_break: true };

/// `TorchScript.TryGetSupportBlockForFace`: the block a torch placed in `occupied` with `face` rests on.
/// Up -> below, Down -> above, East -> -x, West -> +x, North -> -z, South -> +z.
pub fn torch_support_block_for_face(occupied: [i32; 3], face: StructureSupportFace) -> [i32; 3] {
    match face {
        StructureSupportFace::Up => [occupied[0], occupied[1] - 1, occupied[2]],
        StructureSupportFace::Down => [occupied[0], occupied[1] + 1, occupied[2]],
        StructureSupportFace::East => [occupied[0] - 1, occupied[1], occupied[2]],
        StructureSupportFace::West => [occupied[0] + 1, occupied[1], occupied[2]],
        StructureSupportFace::North => [occupied[0], occupied[1], occupied[2] - 1],
        StructureSupportFace::South => [occupied[0], occupied[1], occupied[2] + 1],
    }
}

/// `BlockInteraction.ResolveTorchPlacementFace`.
pub fn resolve_torch_placement_face(normal: [f32; 3]) -> StructureSupportFace {
    let abs_x = normal[0].abs();
    let abs_y = normal[1].abs();
    let abs_z = normal[2].abs();

    if abs_y >= abs_x && abs_y >= abs_z {
        return if normal[1] >= 0.0 { StructureSupportFace::Up } else { StructureSupportFace::Down };
    }
    if abs_x >= abs_z {
        return if normal[0] >= 0.0 { StructureSupportFace::East } else { StructureSupportFace::West };
    }
    if normal[2] >= 0.0 { StructureSupportFace::North } else { StructureSupportFace::South }
}

/// Structure / tree queries needed by break & place rules (StructureManager / EcsTreeWorldBridge).
pub trait StructureQueries {
    /// `StructureManager.HasBlockingStructureAttachedToBlock || EcsTreeWorldBridge.HasTreeAttachedToBlock`.
    fn has_blocking_structure_attached_to_block(&self, x: i32, y: i32, z: i32) -> bool;
    /// `StructureManager.HasAnyStructureAttachedToBlock || EcsTreeWorldBridge.HasTreeAttachedToBlock`.
    fn has_any_structure_attached_to_block(&self, x: i32, y: i32, z: i32) -> bool;
    /// `StructureManager.HasStructureAttachedToSupportSlot`.
    fn has_structure_attached_to_support_slot(&self, x: i32, y: i32, z: i32, face: StructureSupportFace) -> bool;
}

/// No structures at all.
pub struct NoStructures;
impl StructureQueries for NoStructures {
    fn has_blocking_structure_attached_to_block(&self, _: i32, _: i32, _: i32) -> bool {
        false
    }
    fn has_any_structure_attached_to_block(&self, _: i32, _: i32, _: i32) -> bool {
        false
    }
    fn has_structure_attached_to_support_slot(&self, _: i32, _: i32, _: i32, _: StructureSupportFace) -> bool {
        false
    }
}

// ---------------------------------------------------------------------------------------------
// Targeting (TryGetTargetPoint scoring) and reach
// ---------------------------------------------------------------------------------------------

/// One raycast candidate for [`pick_target`].
#[derive(Clone, Copy, Debug)]
pub struct RayHitCandidate {
    pub distance: f32,
    /// Hit normal.
    pub normal: [f32; 3],
    /// Normalised ray direction (`ray.direction.normalized`).
    pub ray_dir: [f32; 3],
    pub is_entity: bool,
    pub is_trigger: bool,
}

/// Result of the scoring pass in `TryGetTargetPoint`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PickResult {
    /// Index into the candidate slice.
    pub index: usize,
    pub score: f32,
    pub is_entity: bool,
}

/// Port of the world/entity score selection in `TryGetTargetPoint` (triggers ignored). The ECS tree
/// comparison (`treeScore = treeHit.Distance - 0.15f; if (treeScore < bestScore)`) is left to the caller
/// using `PickResult::score`.
pub fn pick_target(hits: &[RayHitCandidate]) -> Option<PickResult> {
    let mut best_entity_score = f32::INFINITY;
    let mut best_world_score = f32::INFINITY;
    let mut best_entity: Option<usize> = None;
    let mut best_world: Option<usize> = None;

    for (i, h) in hits.iter().enumerate() {
        if h.is_trigger {
            continue;
        }
        let dist = h.distance;
        // Vector3.Dot(h.normal, -ray.direction.normalized)
        let dot = h.normal[0] * -h.ray_dir[0] + h.normal[1] * -h.ray_dir[1] + h.normal[2] * -h.ray_dir[2];
        let normal_penalty = NORMAL_PENALTY_FACTOR * (1.0 - dot.abs());
        let mut score = dist + normal_penalty;
        if h.is_entity {
            score -= ENTITY_PICK_SCORE_BONUS;
        }
        if h.is_entity {
            if score < best_entity_score {
                best_entity_score = score;
                best_entity = Some(i);
            }
        } else if score < best_world_score {
            best_world_score = score;
            best_world = Some(i);
        }
    }

    if best_entity_score < f32::INFINITY && best_entity_score <= best_world_score + ENTITY_PICK_MARGIN {
        return best_entity.map(|index| PickResult { index, score: best_entity_score, is_entity: true });
    }
    if best_world_score < f32::INFINITY {
        return best_world.map(|index| PickResult { index, score: best_world_score, is_entity: false });
    }
    None
}

/// Adjusted target point: for non-entity hits `point -= normal * 0.02f`.
pub fn adjust_hit_point(point: [f32; 3], normal: [f32; 3], is_entity: bool) -> [f32; 3] {
    if is_entity {
        return point;
    }
    [point[0] - normal[0] * HIT_POINT_INSET, point[1] - normal[1] * HIT_POINT_INSET, point[2] - normal[2] * HIT_POINT_INSET]
}

/// `Vector3.Distance(player.position, hitPoint) > maxDistanceFromPlayer` negated.
pub fn is_within_reach(player_pos: [f32; 3], hit_point: [f32; 3]) -> bool {
    !(distance(player_pos, hit_point) > MAX_DISTANCE_FROM_PLAYER)
}

// ---------------------------------------------------------------------------------------------
// Breaking blocks (BlockInteraction.LeftMouseDown block branch)
// ---------------------------------------------------------------------------------------------

/// `GetDamagePeriod(isCreative)`.
pub fn damage_period(speed_of_damage_block: f32, is_creative: bool) -> f32 {
    if is_creative {
        (speed_of_damage_block * 0.5).max(0.02)
    } else {
        speed_of_damage_block
    }
}

/// `SetSpeedDamage(value)`: `Mathf.Max(0.01f, value)`.
pub fn clamp_speed_damage(value: f32) -> f32 {
    value.max(0.01)
}

/// Damage dealt per hit tick: `Mathf.Max(1, Mathf.RoundToInt(currentAbility))`.
pub fn damage_per_hit(current_ability: f32) -> i32 {
    round_to_int(current_ability).max(1)
}

/// Mutable break-progress state of `BlockInteraction`.
#[derive(Clone, Debug)]
pub struct BreakState {
    /// `lastDestroyBlockPos` (`Vector3Int.zero` means "no target" - same sentinel as C#).
    pub last_destroy_block_pos: [i32; 3],
    /// `countOfDamageBlockInCoord` = remaining hardness.
    pub count_of_damage_block: i32,
    /// `timeOfNextDamageBlock`.
    pub time_of_next_damage_block: f32,
    /// `speedOfDamageBlock` (set by `SetSpeedDamage`).
    pub speed_of_damage_block: f32,
    /// `nextAttackAllowedTime`.
    pub next_attack_allowed_time: f32,
    /// `suppressCreativeEntityBreakUntilRelease`.
    pub suppress_creative_entity_break_until_release: bool,
}

impl Default for BreakState {
    fn default() -> Self {
        Self {
            last_destroy_block_pos: [0, 0, 0],
            count_of_damage_block: 0,
            time_of_next_damage_block: 0.0,
            speed_of_damage_block: SPEED_OF_DAMAGE_BLOCK_PREFAB,
            next_attack_allowed_time: 0.0,
            suppress_creative_entity_break_until_release: false,
        }
    }
}

impl BreakState {
    /// `SetSpeedDamage(value)`.
    pub fn set_speed_damage(&mut self, value: f32, now: f32) {
        self.speed_of_damage_block = clamp_speed_damage(value);
        self.time_of_next_damage_block = now;
    }

    /// `LeftMouseHandle(true)`.
    pub fn on_left_press(&mut self, now: f32) {
        self.time_of_next_damage_block = now;
        self.last_destroy_block_pos = [0, 0, 0];
    }

    /// `LeftMouseButtonUp`.
    pub fn on_left_release(&mut self) {
        self.suppress_creative_entity_break_until_release = false;
    }

    /// `ForceStopInteraction`.
    pub fn force_stop(&mut self) {
        self.time_of_next_damage_block = 0.0;
        self.last_destroy_block_pos = [0, 0, 0];
        self.count_of_damage_block = 0;
        self.suppress_creative_entity_break_until_release = false;
    }

    /// `TryConsumeLocalAttackCooldown`.
    pub fn try_consume_attack_cooldown(&mut self, now: f32, attack_cooldown_seconds: f32) -> bool {
        if now < self.next_attack_allowed_time {
            return false;
        }
        self.next_attack_allowed_time = now + attack_cooldown_seconds.max(0.05);
        true
    }
}

/// What `LeftMouseDown` decided for a block target this tick.
#[derive(Clone, Debug, PartialEq)]
pub enum BreakOutcome {
    /// Survival and the held tool is not allowed for this block (state reset, interact false).
    ToolNotAllowed,
    /// Survival and a blocking structure/tree is attached to the block.
    BlockedByStructure,
    /// Target (re)selected or damage period not elapsed yet; nothing else happened.
    Waiting,
    /// Survival: damage applied, `remaining` hardness left (> 0).
    Damaged { remaining: i32 },
    /// Survival: the block reached 0 and a break request is sent (`spawnDrops = true`).
    /// `spend_tool` = `currentTool != Hand` (server spends durability via `spendActiveToolOnSuccess`).
    Broken { spawn_drops: bool, spend_tool: bool },
    /// Creative: instant break without drops. `suppress_entity_break` = `HasAnyStructureAttachedToBlock`.
    InstantBreakNoDrop { suppress_entity_break: bool },
    /// Block was not solid at the moment of removal (`TryRemoveBlock` returned false).
    RemoveFailed,
}

/// Input for [`break_block_tick`].
#[derive(Clone, Copy, Debug)]
pub struct BreakInput {
    pub now: f32,
    pub is_creative: bool,
    pub current_tool: ToolType,
    pub current_ability: f32,
    /// Block type at the targeted position.
    pub target_block: u8,
    /// `Vector3Int(floor(hitPoint))`.
    pub new_pos: [i32; 3],
}

/// One `LeftMouseDown` evaluation against a block target (after the reach check, entity / tree branches
/// already excluded). Mirrors the C# order of operations exactly:
/// 1. tool gate (survival), 2. same-target tracking (hardness seeds the counter, survival resets the
/// timer), 3. blocking structure gate, 4. damage-period gate, 5. creative instant break, 6. damage on
/// repeated target, 7. removal when the counter is <= 0.
pub fn break_block_tick(state: &mut BreakState, structures: &dyn StructureQueries, inp: BreakInput) -> BreakOutcome {
    if !inp.is_creative && !is_tool_allowed_for(inp.target_block, inp.current_tool) {
        state.last_destroy_block_pos = [0, 0, 0];
        return BreakOutcome::ToolNotAllowed;
    }

    let is_same_target = inp.new_pos == state.last_destroy_block_pos;
    if !is_same_target {
        state.last_destroy_block_pos = inp.new_pos;
        state.count_of_damage_block = block_hardness(inp.target_block);
        if !inp.is_creative {
            state.time_of_next_damage_block = inp.now;
        }
    }

    let blocking = structures.has_blocking_structure_attached_to_block(inp.new_pos[0], inp.new_pos[1], inp.new_pos[2]);
    if !inp.is_creative && blocking {
        return BreakOutcome::BlockedByStructure;
    }

    if inp.now < state.time_of_next_damage_block {
        return BreakOutcome::Waiting;
    }
    let period = damage_period(state.speed_of_damage_block, inp.is_creative);
    state.time_of_next_damage_block = inp.now + period;

    if inp.is_creative {
        let any = structures.has_any_structure_attached_to_block(inp.new_pos[0], inp.new_pos[1], inp.new_pos[2]);
        state.suppress_creative_entity_break_until_release = any;
        // InstantBreakNoDrop: returns early (no state reset) when the target is not solid
        if !b::is_solid(inp.target_block) {
            return BreakOutcome::RemoveFailed;
        }
        state.last_destroy_block_pos = [0, 0, 0];
        state.count_of_damage_block = 0;
        return BreakOutcome::InstantBreakNoDrop { suppress_entity_break: any };
    }

    if is_same_target {
        let dmg = damage_per_hit(inp.current_ability);
        state.count_of_damage_block -= dmg;
        if state.count_of_damage_block > 0 {
            return BreakOutcome::Damaged { remaining: state.count_of_damage_block };
        }
    }

    if state.count_of_damage_block <= 0 {
        // TryRemoveBlock: target must be solid
        if !b::is_solid(inp.target_block) {
            state.last_destroy_block_pos = [0, 0, 0];
            state.count_of_damage_block = 0;
            return BreakOutcome::RemoveFailed;
        }
        state.last_destroy_block_pos = [0, 0, 0];
        state.count_of_damage_block = 0;
        return BreakOutcome::Broken { spawn_drops: true, spend_tool: inp.current_tool != ToolType::Hand };
    }

    BreakOutcome::Waiting
}

// ---------------------------------------------------------------------------------------------
// Placing blocks (BlockInteraction.TryPlaceBlock block branch)
// ---------------------------------------------------------------------------------------------

/// `placePoint = floor(hit.point + hit.normal * 0.5f)` (uses the raw hit point, not the inset one).
pub fn compute_place_point(hit_point_raw: [f32; 3], hit_normal: [f32; 3]) -> [i32; 3] {
    let p = [
        hit_point_raw[0] + hit_normal[0] * 0.5,
        hit_point_raw[1] + hit_normal[1] * 0.5,
        hit_point_raw[2] + hit_normal[2] * 0.5,
    ];
    [floor_to_int(p[0]), floor_to_int(p[1]), floor_to_int(p[2])]
}

/// Client side gate in `TryPlaceBlock`: reach distance (hit point from player position) and "not in the
/// player's own block / the block above".
pub fn client_place_allowed(
    player_pos: [f32; 3],
    hit_point: [f32; 3],
    place_point: [i32; 3],
    player_block_position: [i32; 3],
) -> bool {
    if distance(player_pos, hit_point) > MAX_DISTANCE_FROM_PLAYER
        || place_point == player_block_position
        || place_point == [player_block_position[0], player_block_position[1] + 1, player_block_position[2]]
    {
        return false;
    }
    true
}

/// Client check for entity placing of torches (`PlaceMode.Entity` + `ItemType.Torch`).
/// Returns the face to send, or `None` when the placement is rejected locally.
pub fn torch_client_face(
    normal: [f32; 3],
    place_point: [i32; 3],
    structures: &dyn StructureQueries,
) -> Option<StructureSupportFace> {
    let face = resolve_torch_placement_face(normal);
    if face == StructureSupportFace::Down {
        return None;
    }
    let support = torch_support_block_for_face(place_point, face);
    if structures.has_structure_attached_to_support_slot(support[0], support[1], support[2], face) {
        return None;
    }
    Some(face)
}

/// Server side torch check in `PlayerBuildNet.CmdPlaceEntity` (occupied block uses
/// `floor(pos.y + 0.5f)`). Returns false when rejected.
pub fn server_torch_support_ok(pos: [f32; 3], raw_face: u8, structures: &dyn StructureQueries) -> bool {
    let face = StructureSupportFace::from_u8_clamped(raw_face);
    if face == StructureSupportFace::Down {
        return false;
    }
    let occupied = [floor_to_int(pos[0]), floor_to_int(pos[1] + 0.5), floor_to_int(pos[2])];
    let support = torch_support_block_for_face(occupied, face);
    !structures.has_structure_attached_to_support_slot(support[0], support[1], support[2], face)
}

/// Spawn position of a placed entity (`new Vector3(placePoint.x + 0.5f, placePoint.y + 0.01f, placePoint.z + 0.5f)`).
pub fn entity_spawn_pos(place_point: [i32; 3]) -> [f32; 3] {
    [place_point[0] as f32 + 0.5, place_point[1] as f32 + 0.01, place_point[2] as f32 + 0.5]
}

/// Spawn position of a seed/plant on the targeted block (`TryPlantSeedlike`): `(wx+0.5, wy+1+0.01, wz+0.5)`.
pub fn plant_spawn_pos(hit_point: [f32; 3]) -> [f32; 3] {
    let wx = floor_to_int(hit_point[0]);
    let wy = floor_to_int(hit_point[1]);
    let wz = floor_to_int(hit_point[2]);
    let plant_y = wy + 1;
    [wx as f32 + 0.5, plant_y as f32 + 0.01, wz as f32 + 0.5]
}

/// Save position of a placed structure: `floor(x), floor(y + 0.5f), floor(z)`.
pub fn structure_save_pos(spawn_pos: [f32; 3]) -> [f32; 3] {
    [spawn_pos[0].floor(), (spawn_pos[1] + 0.5).floor(), spawn_pos[2].floor()]
}

// ---------------------------------------------------------------------------------------------
// Tilling
// ---------------------------------------------------------------------------------------------

/// Result of the client side `ItemRmbAction.TillSoil` branch: the block to request (placed = true),
/// or `None` when the block has no tilled variant (or is not solid).
pub fn till_target(block_under_cursor: u8) -> Option<u8> {
    if !b::is_solid(block_under_cursor) {
        return None;
    }
    tilled_variant(block_under_cursor)
}

/// `WorldBlockSync.IsValidTillReplacement`.
pub fn is_valid_till_replacement(current_block: Option<u8>, requested_type: i32) -> bool {
    match current_block {
        None => false,
        Some(cur) => {
            if cur == b::AIR {
                return false;
            }
            match tilled_variant(cur) {
                None => false,
                Some(t) => t as i32 == requested_type,
            }
        }
    }
}

/// Whether the tool should be spent for tilling: `!isCreative && currentTool != Hand`.
pub fn till_spends_tool(is_creative: bool, current_tool: ToolType) -> bool {
    !is_creative && current_tool != ToolType::Hand
}

// ---------------------------------------------------------------------------------------------
// Server side block edit (WorldBlockSync.OnServerBlockEditRequest)
// ---------------------------------------------------------------------------------------------

/// Block edit request (`BlockEditRequestMsg`).
#[derive(Clone, Copy, Debug)]
pub struct BlockEditRequest {
    pub chunk: [i32; 3],
    pub local: [i32; 3],
    pub block_type: i32,
    pub placed: bool,
    pub spawn_drops: bool,
    pub spend_active_tool_on_success: bool,
}

/// One drop produced by a block edit, ready for `WorldDropManagerNet.ServerSpawnDrop`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlockDropSpawn {
    pub item_index: i32,
    pub count: i32,
    pub origin: [f32; 3],
    /// Always `Vector3.up`.
    pub dir: [f32; 3],
}

/// Outcome of a server-side block edit.
#[derive(Clone, Debug)]
pub struct BlockEditOutcome {
    /// Request rejected (placement validation) -> nothing changes, nothing is broadcast.
    pub rejected: Option<BuildRejectReason>,
    /// Silently dropped because a blocking structure is on the block (survival break).
    pub denied_by_structure: bool,
    /// Final block type written / broadcast (`placed ? blockType : Air`).
    pub final_type: i32,
    /// Chunk data was loaded.
    pub chunk_loaded: bool,
    /// Block actually changed (set block + mark chunk modified + rebuild + neighbour update).
    pub changed: bool,
    /// Mark `IsModified = true`.
    pub mark_modified: bool,
    /// Spend 1 durability from the owner's active tool (`ServerTryUseActiveTool(1)`).
    pub spend_tool: bool,
    /// `isBreaking`.
    pub is_breaking: bool,
    /// Structures/trees attached on top should be destroyed (`TryDestroyStructuresAttachedToBlock`), with
    /// `structure_drops = !isCreative`.
    pub destroy_attached_structures: Option<DestroyAttached>,
    /// Drops to spawn.
    pub drops: Vec<BlockDropSpawn>,
    /// The edit must be saved (`SaveManager.EnqueueBlock(chunk, local, finalType, placed)`).
    pub enqueue_save: bool,
}

/// Arguments of `TryDestroyStructuresAttachedToBlock` / `TryDestroyTreeAbove`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DestroyAttached {
    pub world: [i32; 3],
    pub structure_drops: bool,
}

/// Port of `OnServerBlockEditRequest` as a pure function. The caller applies `changed`, notifies chunk
/// edits and broadcasts the message (`BlockEditBroadcastMsg` carries `final_type`).
///
/// `world_seed` is `SettingsSaver.CurrentWorldSettings.Seed` (used for the deterministic drop context).
/// `rng` is the `WorldDropManager` singleton RNG when present (singleplayer scene), `None` otherwise
/// (see [`drops::RandomDrop::deterministic_count`]).
#[allow(clippy::too_many_arguments)]
pub fn process_block_edit(
    world: &dyn BlockWorld,
    structures: &dyn StructureQueries,
    req: &BlockEditRequest,
    world_seed: i32,
    actor_is_creative: bool,
    has_actor_identity: bool,
    epsilon: f32,
    overlaps: &mut dyn FnMut(&OverlapBox) -> bool,
    mut rng: Option<&mut drops::DeterministicRng>,
) -> BlockEditOutcome {
    let mut out = BlockEditOutcome {
        rejected: None,
        denied_by_structure: false,
        final_type: 0,
        chunk_loaded: false,
        changed: false,
        mark_modified: false,
        spend_tool: false,
        is_breaking: false,
        destroy_attached_structures: None,
        drops: Vec::new(),
        enqueue_save: false,
    };

    if (req.local[0] as u32) >= CHUNK_WIDTH as u32
        || (req.local[1] as u32) >= CHUNK_HEIGHT as u32
        || (req.local[2] as u32) >= CHUNK_DEPTH as u32
    {
        out.rejected = Some(BuildRejectReason::OutOfBounds);
        return out;
    }

    let data = world.get_block(req.chunk, req.local);

    if req.placed {
        let is_valid_till = is_valid_till_replacement(data, req.block_type);
        if !is_valid_till {
            if let Err(reason) = can_place_block(world, req.chunk, req.local, epsilon, overlaps) {
                out.rejected = Some(reason);
                return out;
            }
        }
    }

    let final_type = if req.placed { req.block_type } else { b::AIR as i32 };
    out.final_type = final_type;
    out.enqueue_save = true;

    if let Some(old_type) = data {
        out.chunk_loaded = true;
        let current = old_type as i32;
        let changed = current != final_type;

        let is_breaking = !req.placed && final_type == b::AIR as i32;
        out.is_breaking = is_breaking;
        let wpos = chunk_local_to_world(req.chunk, req.local);
        if changed
            && is_breaking
            && !actor_is_creative
            && structures.has_blocking_structure_attached_to_block(wpos[0], wpos[1], wpos[2])
        {
            out.denied_by_structure = true;
            // C# returns here, after `SaveManager.EnqueueBlock` was already called (kept faithful).
            return out;
        }

        let is_till_replacement = changed
            && req.placed
            && tilled_variant(old_type).map(|t| t as i32 == final_type).unwrap_or(false);

        let mut drops_table: Option<&'static [drops::RandomDrop]> = None;
        if changed && req.spawn_drops && !actor_is_creative {
            if is_breaking && b::is_solid(old_type) {
                drops_table = drops::block_drop_items(old_type);
            } else if is_till_replacement {
                drops_table = drops::block_tilled_drop_items(old_type);
            }
        }

        if changed {
            out.changed = true;
            out.mark_modified = true;
            if req.spend_active_tool_on_success && has_actor_identity {
                out.spend_tool = true;
            }
        }

        if let Some(table) = drops_table {
            if !table.is_empty() && changed {
                let world_pos = [
                    (req.chunk[0] * CHUNK_WIDTH + req.local[0]) as f32 + 0.5,
                    req.local[1] as f32 + 0.75,
                    (req.chunk[2] * CHUNK_DEPTH + req.local[2]) as f32 + 0.5,
                ];
                for (i, rd) in table.iter().enumerate() {
                    let h = drops::make_drop_context(world_seed, req.chunk, req.local, old_type as i32, rd.item as i32, i as i32);
                    let cnt = rd.deterministic_count(h, rng.as_deref_mut());
                    if cnt <= 0 {
                        continue;
                    }
                    let mut jitter = drops::make_drop_jitter(h);
                    jitter[1] = 0.15;
                    out.drops.push(BlockDropSpawn {
                        item_index: rd.item as i32,
                        count: cnt,
                        origin: [world_pos[0] + jitter[0], world_pos[1] + jitter[1], world_pos[2] + jitter[2]],
                        dir: [0.0, 1.0, 0.0],
                    });
                }
            }
        }

        if changed && is_breaking {
            out.destroy_attached_structures = Some(DestroyAttached { world: wpos, structure_drops: !actor_is_creative });
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    struct OneChunk {
        blocks: std::collections::HashMap<[i32; 3], u8>,
    }
    impl BlockWorld for OneChunk {
        fn get_block(&self, chunk: [i32; 3], local: [i32; 3]) -> Option<u8> {
            if chunk != [0, 0, 0] {
                return None;
            }
            Some(*self.blocks.get(&local).unwrap_or(&b::AIR))
        }
    }

    #[test]
    fn hardness_table_matches_block_database() {
        assert_eq!(block_hardness(b::GRASS), 6);
        assert_eq!(block_hardness(b::DIRT), 4);
        assert_eq!(block_hardness(b::STONE), 15);
        assert_eq!(block_hardness(b::SAND), 2);
        assert_eq!(block_hardness(b::BRICK_BLOCK), 16);
        assert_eq!(block_hardness(b::TILLED_DIRT), 3);
        assert_eq!(block_hardness(b::BUBBLE_ICE), 1);
        assert_eq!(block_hardness(b::SEQUOIA_BOARDS), 16);
        assert_eq!(block_hardness(b::QUARTZ_BRICKS), 8);
    }

    #[test]
    fn tool_gate() {
        assert!(is_tool_allowed_for(b::DIRT, ToolType::Hand));
        assert!(is_tool_allowed_for(b::DIRT, ToolType::Shovel));
        assert!(!is_tool_allowed_for(b::DIRT, ToolType::Pickaxe));
        assert!(!is_tool_allowed_for(b::STONE, ToolType::Hand));
        assert!(is_tool_allowed_for(b::STONE, ToolType::Pickaxe));
        assert!(is_tool_allowed_for(b::OAK_BOARDS, ToolType::Axe));
        assert!(is_tool_allowed_for(b::BUBBLE_ICE, ToolType::Axe));
        // no definition lists tools for tilled dirt -> everything allowed
        assert!(is_tool_allowed_for(b::TILLED_DIRT, ToolType::Axe));
    }

    #[test]
    fn tool_abilities() {
        assert_eq!(Tool::StoneAxe.ability(), 6.0);
        assert_eq!(Tool::IronPickaxe.ability(), 8.0);
        assert_eq!(ability_for_tool_type(ToolType::Shovel), 2.5);
        assert_eq!(damage_per_hit(2.5), 2); // banker's rounding
        assert_eq!(damage_per_hit(0.4), 1);
        assert_eq!(damage_per_hit(4.0), 4);
    }

    #[test]
    fn damage_periods() {
        assert_eq!(damage_period(0.5, false), 0.5);
        assert_eq!(damage_period(0.35, true), 0.175);
        assert_eq!(damage_period(0.02, true), 0.02);
        assert_eq!(clamp_speed_damage(0.0), 0.01);
    }

    #[test]
    fn survival_break_sequence_hand_on_sand() {
        // sand hardness 2, hand ability 1, period 0.5
        let mut st = BreakState::default();
        let mut t = 0.0f32;
        st.on_left_press(t);
        let inp = |now: f32| BreakInput {
            now,
            is_creative: false,
            current_tool: ToolType::Hand,
            current_ability: 1.0,
            target_block: b::SAND,
            new_pos: [5, 40, 5],
        };
        // first tick selects the target (no damage on first contact)
        assert_eq!(break_block_tick(&mut st, &NoStructures, inp(t)), BreakOutcome::Waiting);
        assert_eq!(st.count_of_damage_block, 2);
        t += 0.1;
        assert_eq!(break_block_tick(&mut st, &NoStructures, inp(t)), BreakOutcome::Waiting); // period not elapsed
        // first tick set time_of_next = 0 + period? (first tick passed the gate: next = 0.5)
        t = 0.5;
        assert_eq!(break_block_tick(&mut st, &NoStructures, inp(t)), BreakOutcome::Damaged { remaining: 1 });
        t = 1.0;
        assert_eq!(
            break_block_tick(&mut st, &NoStructures, inp(t)),
            BreakOutcome::Broken { spawn_drops: true, spend_tool: false }
        );
        assert_eq!(st.last_destroy_block_pos, [0, 0, 0]);
    }

    #[test]
    fn tool_not_allowed_resets() {
        let mut st = BreakState::default();
        st.last_destroy_block_pos = [1, 2, 3];
        let r = break_block_tick(
            &mut st,
            &NoStructures,
            BreakInput { now: 0.0, is_creative: false, current_tool: ToolType::Hand, current_ability: 1.0, target_block: b::STONE, new_pos: [1, 2, 3] },
        );
        assert_eq!(r, BreakOutcome::ToolNotAllowed);
        assert_eq!(st.last_destroy_block_pos, [0, 0, 0]);
    }

    #[test]
    fn creative_instant_break() {
        let mut st = BreakState::default();
        st.set_speed_damage(0.35, 0.0);
        let r = break_block_tick(
            &mut st,
            &NoStructures,
            BreakInput { now: 0.0, is_creative: true, current_tool: ToolType::Hand, current_ability: 1.0, target_block: b::STONE, new_pos: [1, 2, 3] },
        );
        assert_eq!(r, BreakOutcome::InstantBreakNoDrop { suppress_entity_break: false });
        assert!((st.time_of_next_damage_block - 0.175).abs() < 1e-6);
    }

    #[test]
    fn place_point_and_reach() {
        // hitting the top of a block at y=10 (normal +Y): hit point y=11.0
        assert_eq!(compute_place_point([3.3, 11.0, 4.7], [0.0, 1.0, 0.0]), [3, 11, 4]);
        assert_eq!(compute_place_point([3.3, 10.5, 4.0], [0.0, 0.0, -1.0]), [3, 10, 3]);
        assert!(client_place_allowed([0.0, 0.0, 0.0], [3.0, 0.0, 0.0], [3, 0, 0], PLAYER_BLOCK_POSITION_PREFAB));
        assert!(!client_place_allowed([0.0, 0.0, 0.0], [7.0, 0.0, 0.0], [7, 0, 0], PLAYER_BLOCK_POSITION_PREFAB));
        assert!(!client_place_allowed([0.0, 49.0, -40.0], [2.0, 49.0, -40.0], [2, 49, -40], PLAYER_BLOCK_POSITION_PREFAB));
        assert!(!client_place_allowed([0.0, 49.0, -40.0], [2.0, 50.0, -40.0], [2, 50, -40], PLAYER_BLOCK_POSITION_PREFAB));
        assert!(is_within_reach([0.0; 3], [6.0, 0.0, 0.0]));
        assert!(!is_within_reach([0.0; 3], [6.01, 0.0, 0.0]));
    }

    #[test]
    fn validator_reasons() {
        let mut w = OneChunk { blocks: Default::default() };
        w.blocks.insert([1, 1, 1], b::STONE);
        let mut none = |_: &OverlapBox| false;
        assert_eq!(can_place_block(&w, [0, 0, 0], [16, 0, 0], 0.001, &mut none), Err(BuildRejectReason::OutOfBounds));
        assert_eq!(can_place_block(&w, [0, 0, 0], [0, 256, 0], 0.001, &mut none), Err(BuildRejectReason::OutOfBounds));
        assert_eq!(can_place_block(&w, [3, 0, 3], [0, 0, 0], 0.001, &mut none), Err(BuildRejectReason::ChunkNotLoaded));
        assert_eq!(can_place_block(&w, [0, 0, 0], [1, 1, 1], 0.001, &mut none), Err(BuildRejectReason::TargetNotAir));
        assert_eq!(can_place_block(&w, [0, 0, 0], [2, 2, 2], 0.001, &mut none), Ok(()));
        let mut always = |_: &OverlapBox| true;
        assert_eq!(can_place_block(&w, [0, 0, 0], [2, 2, 2], 0.001, &mut always), Err(BuildRejectReason::OverlapsRigidbody));
        // box extents 0.5 - eps
        let mut seen = None;
        let mut grab = |b: &OverlapBox| {
            seen = Some(*b);
            false
        };
        can_place_block(&w, [0, 0, 0], [2, 2, 2], 0.001, &mut grab).unwrap();
        let s = seen.unwrap();
        assert_eq!(s.center, [2.5, 2.5, 2.5]);
        assert!((s.half_extents[0] - 0.499).abs() < 1e-6);
        assert_eq!(BuildRejectReason::Unknown as i32, 7);
    }

    #[test]
    fn player_overlap() {
        let bx = |x: i32, y: i32, z: i32| OverlapBox {
            center: [x as f32 + 0.5, y as f32 + 0.5, z as f32 + 0.5],
            half_extents: [0.499; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
        };
        // player standing at (0.5, 10, 0.5): block at his feet and head overlap
        let p = [0.5, 10.0, 0.5];
        assert!(player_capsule_overlaps_box(p, &bx(0, 10, 0)));
        assert!(player_capsule_overlaps_box(p, &bx(0, 11, 0)));
        assert!(!player_capsule_overlaps_box(p, &bx(0, 12, 0)));
        assert!(!player_capsule_overlaps_box(p, &bx(0, 9, 0)));
        assert!(!player_capsule_overlaps_box(p, &bx(2, 10, 0)));
    }

    #[test]
    fn torch_faces() {
        assert_eq!(resolve_torch_placement_face([0.0, 1.0, 0.0]), StructureSupportFace::Up);
        assert_eq!(resolve_torch_placement_face([0.0, -1.0, 0.0]), StructureSupportFace::Down);
        assert_eq!(resolve_torch_placement_face([1.0, 0.0, 0.0]), StructureSupportFace::East);
        assert_eq!(resolve_torch_placement_face([-1.0, 0.0, 0.0]), StructureSupportFace::West);
        assert_eq!(resolve_torch_placement_face([0.0, 0.0, 1.0]), StructureSupportFace::North);
        assert_eq!(resolve_torch_placement_face([0.0, 0.0, -1.0]), StructureSupportFace::South);
        assert_eq!(torch_support_block_for_face([5, 5, 5], StructureSupportFace::Up), [5, 4, 5]);
        assert_eq!(torch_support_block_for_face([5, 5, 5], StructureSupportFace::East), [4, 5, 5]);
        assert_eq!(torch_support_block_for_face([5, 5, 5], StructureSupportFace::North), [5, 5, 4]);
        assert_eq!(torch_support_block_for_face([5, 5, 5], StructureSupportFace::South), [5, 5, 6]);
        assert!(TORCH_SUPPORT_BREAK_POLICY.destroy_on_support_break);
        assert!(!TORCH_SUPPORT_BREAK_POLICY.blocks_support_break_in_survival);
        assert!(StructureSupportBreakPolicy::default().blocks_support_break_in_survival);
    }

    #[test]
    fn tilling() {
        assert_eq!(till_target(b::DIRT), Some(b::TILLED_DIRT));
        assert_eq!(till_target(b::GRASS), Some(b::DIRT));
        assert_eq!(till_target(b::FROZEN_GRASS), Some(b::FROZEN_DIRT));
        assert_eq!(till_target(b::STONE), None);
        assert!(is_valid_till_replacement(Some(b::DIRT), b::TILLED_DIRT as i32));
        assert!(!is_valid_till_replacement(Some(b::DIRT), b::STONE as i32));
        assert!(!is_valid_till_replacement(Some(b::AIR), b::DIRT as i32));
        assert!(!is_valid_till_replacement(None, 1));
    }

    #[test]
    fn server_break_spawns_drops_and_saves() {
        let mut w = OneChunk { blocks: Default::default() };
        w.blocks.insert([3, 10, 3], b::STONE);
        let mut none = |_: &OverlapBox| false;
        let req = BlockEditRequest {
            chunk: [0, 0, 0],
            local: [3, 10, 3],
            block_type: 0,
            placed: false,
            spawn_drops: true,
            spend_active_tool_on_success: true,
        };
        let out = process_block_edit(&w, &NoStructures, &req, 12345, false, true, 0.001, &mut none, None);
        assert!(out.changed && out.is_breaking && out.spend_tool && out.enqueue_save);
        assert_eq!(out.final_type, 0);
        // stone drops StonePart 6..=10 (single entry)
        assert_eq!(out.drops.len(), 1);
        assert_eq!(out.drops[0].item_index, 22);
        assert!(out.drops[0].count >= 6 && out.drops[0].count <= 10);
        assert_eq!(out.drops[0].dir, [0.0, 1.0, 0.0]);
        assert!((out.drops[0].origin[1] - 10.9).abs() < 1e-5); // 10 + 0.75 + 0.15
        // creative: no drops
        let out2 = process_block_edit(&w, &NoStructures, &req, 12345, true, true, 0.001, &mut none, None);
        assert!(out2.changed && out2.drops.is_empty());
        // placing on a non air target is rejected
        let place = BlockEditRequest { placed: true, block_type: b::DIRT as i32, ..req };
        let out3 = process_block_edit(&w, &NoStructures, &place, 12345, false, true, 0.001, &mut none, None);
        assert_eq!(out3.rejected, Some(BuildRejectReason::TargetNotAir));
    }

    #[test]
    fn server_till_replacement_drops() {
        let mut w = OneChunk { blocks: Default::default() };
        w.blocks.insert([3, 10, 3], b::GRASS);
        let mut none = |_: &OverlapBox| false;
        let req = BlockEditRequest {
            chunk: [0, 0, 0],
            local: [3, 10, 3],
            block_type: b::DIRT as i32,
            placed: true,
            spawn_drops: true,
            spend_active_tool_on_success: true,
        };
        let out = process_block_edit(&w, &NoStructures, &req, 1, false, true, 0.001, &mut none, None);
        assert!(out.changed && !out.is_breaking && out.rejected.is_none());
        // tilled grass drops GrassPart 1..=2
        assert_eq!(out.drops.len(), 1);
        assert_eq!(out.drops[0].item_index, 42);
    }

    #[test]
    fn pick_target_prefers_entity_within_margin() {
        let hits = [
            RayHitCandidate { distance: 3.0, normal: [0.0, 1.0, 0.0], ray_dir: [0.0, -1.0, 0.0], is_entity: false, is_trigger: false },
            RayHitCandidate { distance: 3.2, normal: [0.0, 1.0, 0.0], ray_dir: [0.0, -1.0, 0.0], is_entity: true, is_trigger: false },
        ];
        let r = pick_target(&hits).unwrap();
        assert!(r.is_entity && r.index == 1);
        let far = [
            hits[0],
            RayHitCandidate { distance: 3.6, ..hits[1] },
        ];
        assert!(!pick_target(&far).unwrap().is_entity);
        assert!(pick_target(&[]).is_none());
    }
}
