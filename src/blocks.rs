//! BlockType ids (same numbering as the Unity enum) and solidity.
pub const AIR: u8 = 0;
pub const GRASS: u8 = 1;
pub const DIRT: u8 = 2;
pub const STONE: u8 = 3;
pub const FOREST_FLOOR: u8 = 4;
pub const OAK_BOARDS: u8 = 5;
pub const SAND: u8 = 6;
pub const CLAY: u8 = 7;
pub const BRICK_BLOCK: u8 = 8;
pub const BIRCH_BOARDS: u8 = 9;
pub const TAIGA_GRASS: u8 = 10;
pub const PINE_BOARDS: u8 = 11;
pub const TILLED_DIRT: u8 = 12;
pub const FROZEN_DIRT: u8 = 13;
pub const FROZEN_STONE: u8 = 14;
pub const FROZEN_GRASS: u8 = 15;
pub const BUBBLE_ICE: u8 = 16;
pub const SEQUOIA_BOARDS: u8 = 17;
pub const ROWAN_BOARDS: u8 = 18;
pub const SEA_BUCHTHORN_BOARDS: u8 = 19;
pub const QUARTZ_BRICKS: u8 = 20;

/// BlockDatabase.Get(type).IsSolid: every defined block except Air is solid.
#[inline]
pub fn is_solid(b: u8) -> bool {
    b != AIR && b <= QUARTZ_BRICKS
}
