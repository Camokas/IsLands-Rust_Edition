//! Port of `Systems/World/Blocks/BlockDataBase.cs` + `BlockType.cs` (the `BlockDefinition` part).
//! BlockType ids are the constants in `crate::blocks` (identical to the C# enum; `None = -1` is `NONE` here).
//! The table is generated from the C# source.

use crate::items::ItemType;

/// `BlockType.None`.
pub const NONE: i32 = -1;

/// `WorldDropManager.RandomDrop`. `chance` is always 1.0 for the block tables.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RandomDrop {
    pub item: ItemType,
    pub min_drop: i32,
    pub max_drop: i32,
    pub chance: f32,
}

impl RandomDrop {
    /// `new RandomDrop(item, min, max)` (swaps if min > max).
    pub const fn new_range(item: ItemType, min_drop: i32, max_drop: i32) -> RandomDrop {
        if min_drop > max_drop {
            RandomDrop { item, min_drop: max_drop, max_drop: min_drop, chance: 1.0 }
        } else {
            RandomDrop { item, min_drop, max_drop, chance: 1.0 }
        }
    }
    /// `new RandomDrop(item, count)`.
    pub const fn new_count(item: ItemType, count: i32) -> RandomDrop {
        RandomDrop { item, min_drop: count, max_drop: count, chance: 1.0 }
    }

    /// `RandomDrop.GetCount()` with the roll sources supplied by the caller (the C# uses
    /// `WorldDropManager._rng`): `range_inclusive(min, max)` replaces `_rng.RangeInclusive`,
    /// `unit_random()` replaces `UnityEngine.Random.value` (only reached for 0 < chance < 1 without an rng).
    pub fn get_count(&self, mut range_inclusive: impl FnMut(i32, i32) -> i32, mut chance_roll_0_9999: impl FnMut() -> i32) -> i32 {
        if !self.roll_chance(&mut chance_roll_0_9999) {
            return 0;
        }
        if self.min_drop == self.max_drop {
            return self.min_drop;
        }
        range_inclusive(self.min_drop, self.max_drop)
    }

    fn roll_chance(&self, roll: &mut impl FnMut() -> i32) -> bool {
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
        let r = roll();
        // Mathf.RoundToInt (banker's rounding) of p * 9999f
        let threshold = (p * 9999.0f32).round_ties_even() as i32;
        r < threshold
    }

    /// `RandomDrop.DeterministicCount(context)` for the `WorldDropManager.Instance == null` path
    /// (SplitMix64 fallback). With chance == 1 (all block drops) no roll happens.
    pub fn deterministic_count_fallback(&self, context: u64) -> i32 {
        if self.min_drop == self.max_drop {
            return self.min_drop;
        }
        let (mn, mx) = if self.min_drop > self.max_drop { (self.max_drop, self.min_drop) } else { (self.min_drop, self.max_drop) };
        let span = (mx.wrapping_sub(mn).wrapping_add(1)) as u32;
        let r = splitmix64(context);
        mn.wrapping_add((r % span as u64) as i32)
    }
}

/// `RandomDrop.SplitMix64`.
pub fn splitmix64(x: u64) -> u64 {
    let x = x.wrapping_add(0x9E3779B97F4A7C15);
    let mut z = x;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
    z ^ (z >> 31)
}

/// `BlockDefinition`. `has_drop_list` / `has_tilled_drop_list` record whether the C# `List<RandomDrop>`
/// was non-null (the empty slice is used for null).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlockDefinition {
    pub block_type: u8,
    pub name: &'static str,
    pub drop_items: &'static [RandomDrop],
    pub has_drop_list: bool,
    pub hardness: i32,
    pub max_stack: i32,
    pub is_solid: bool,
    /// `TilledVariant` (`BlockType.None` -> `None`).
    pub tilled_variant: Option<u8>,
    pub tilled_drop_items: &'static [RandomDrop],
    pub has_tilled_drop_list: bool,
}

// @@GENERATED-BEGIN (by scratch gen.py from the C# source; do not edit by hand)
pub const BLOCK_DEFINITION_COUNT: usize = 21;
pub static BLOCK_DEFINITIONS: [BlockDefinition; 21] = [
    BlockDefinition { block_type: crate::blocks::AIR, name: "Air", drop_items: &[], has_drop_list: false, hardness: 0, max_stack: 0, is_solid: false, tilled_variant: None, tilled_drop_items: &[], has_tilled_drop_list: false },
    BlockDefinition { block_type: crate::blocks::GRASS, name: "Grass", drop_items: &[RandomDrop { item: ItemType::DirtPart, min_drop: 6, max_drop: 8, chance: 1.0 }, RandomDrop { item: ItemType::GrassPart, min_drop: 1, max_drop: 2, chance: 1.0 }], has_drop_list: true, hardness: 6, max_stack: 16, is_solid: true, tilled_variant: Some(crate::blocks::DIRT), tilled_drop_items: &[RandomDrop { item: ItemType::GrassPart, min_drop: 1, max_drop: 2, chance: 1.0 }], has_tilled_drop_list: true },
    BlockDefinition { block_type: crate::blocks::DIRT, name: "Dirt", drop_items: &[RandomDrop { item: ItemType::DirtPart, min_drop: 6, max_drop: 10, chance: 1.0 }], has_drop_list: true, hardness: 4, max_stack: 32, is_solid: true, tilled_variant: Some(crate::blocks::TILLED_DIRT), tilled_drop_items: &[], has_tilled_drop_list: false },
    BlockDefinition { block_type: crate::blocks::STONE, name: "Stone", drop_items: &[RandomDrop { item: ItemType::StonePart, min_drop: 6, max_drop: 10, chance: 1.0 }], has_drop_list: true, hardness: 15, max_stack: 32, is_solid: true, tilled_variant: None, tilled_drop_items: &[], has_tilled_drop_list: false },
    BlockDefinition { block_type: crate::blocks::FOREST_FLOOR, name: "Forest Floor", drop_items: &[RandomDrop { item: ItemType::DirtPart, min_drop: 4, max_drop: 6, chance: 1.0 }, RandomDrop { item: ItemType::Stick, min_drop: 0, max_drop: 2, chance: 1.0 }, RandomDrop { item: ItemType::StonePart, min_drop: 0, max_drop: 2, chance: 1.0 }], has_drop_list: true, hardness: 8, max_stack: 24, is_solid: true, tilled_variant: Some(crate::blocks::DIRT), tilled_drop_items: &[RandomDrop { item: ItemType::Stick, min_drop: 0, max_drop: 2, chance: 1.0 }, RandomDrop { item: ItemType::StonePart, min_drop: 0, max_drop: 2, chance: 1.0 }], has_tilled_drop_list: true },
    BlockDefinition { block_type: crate::blocks::OAK_BOARDS, name: "Oak Boards", drop_items: &[RandomDrop { item: ItemType::OakBoardsBlock, min_drop: 1, max_drop: 1, chance: 1.0 }], has_drop_list: true, hardness: 10, max_stack: 32, is_solid: true, tilled_variant: None, tilled_drop_items: &[], has_tilled_drop_list: false },
    BlockDefinition { block_type: crate::blocks::SAND, name: "Sand", drop_items: &[RandomDrop { item: ItemType::SandPart, min_drop: 6, max_drop: 10, chance: 1.0 }], has_drop_list: true, hardness: 2, max_stack: 32, is_solid: true, tilled_variant: None, tilled_drop_items: &[], has_tilled_drop_list: false },
    BlockDefinition { block_type: crate::blocks::CLAY, name: "Clay", drop_items: &[RandomDrop { item: ItemType::Clay, min_drop: 6, max_drop: 10, chance: 1.0 }], has_drop_list: true, hardness: 6, max_stack: 16, is_solid: true, tilled_variant: None, tilled_drop_items: &[], has_tilled_drop_list: false },
    BlockDefinition { block_type: crate::blocks::BRICK_BLOCK, name: "Brick Block", drop_items: &[RandomDrop { item: ItemType::Brick, min_drop: 6, max_drop: 6, chance: 1.0 }], has_drop_list: true, hardness: 16, max_stack: 32, is_solid: true, tilled_variant: None, tilled_drop_items: &[], has_tilled_drop_list: false },
    BlockDefinition { block_type: crate::blocks::BIRCH_BOARDS, name: "Birch Boards", drop_items: &[RandomDrop { item: ItemType::BirchBoardsBlock, min_drop: 1, max_drop: 1, chance: 1.0 }], has_drop_list: true, hardness: 10, max_stack: 32, is_solid: true, tilled_variant: None, tilled_drop_items: &[], has_tilled_drop_list: false },
    BlockDefinition { block_type: crate::blocks::TAIGA_GRASS, name: "Taiga Grass", drop_items: &[RandomDrop { item: ItemType::DirtPart, min_drop: 6, max_drop: 8, chance: 1.0 }, RandomDrop { item: ItemType::GrassPart, min_drop: 1, max_drop: 2, chance: 1.0 }], has_drop_list: true, hardness: 10, max_stack: 32, is_solid: true, tilled_variant: Some(crate::blocks::DIRT), tilled_drop_items: &[RandomDrop { item: ItemType::GrassPart, min_drop: 1, max_drop: 2, chance: 1.0 }], has_tilled_drop_list: true },
    BlockDefinition { block_type: crate::blocks::PINE_BOARDS, name: "Pine Boards Block", drop_items: &[RandomDrop { item: ItemType::PineBoardsBlock, min_drop: 1, max_drop: 1, chance: 1.0 }], has_drop_list: true, hardness: 10, max_stack: 32, is_solid: true, tilled_variant: None, tilled_drop_items: &[], has_tilled_drop_list: false },
    BlockDefinition { block_type: crate::blocks::TILLED_DIRT, name: "Tilled Dirt", drop_items: &[RandomDrop { item: ItemType::DirtPart, min_drop: 6, max_drop: 10, chance: 1.0 }], has_drop_list: true, hardness: 3, max_stack: 32, is_solid: true, tilled_variant: None, tilled_drop_items: &[], has_tilled_drop_list: false },
    BlockDefinition { block_type: crate::blocks::FROZEN_DIRT, name: "Frozen Dirt", drop_items: &[RandomDrop { item: ItemType::DirtPart, min_drop: 6, max_drop: 10, chance: 1.0 }], has_drop_list: true, hardness: 6, max_stack: 32, is_solid: true, tilled_variant: None, tilled_drop_items: &[], has_tilled_drop_list: false },
    BlockDefinition { block_type: crate::blocks::FROZEN_STONE, name: "Frozen Stone", drop_items: &[RandomDrop { item: ItemType::StonePart, min_drop: 6, max_drop: 10, chance: 1.0 }], has_drop_list: true, hardness: 12, max_stack: 32, is_solid: true, tilled_variant: None, tilled_drop_items: &[], has_tilled_drop_list: false },
    BlockDefinition { block_type: crate::blocks::FROZEN_GRASS, name: "Frozen Grass", drop_items: &[RandomDrop { item: ItemType::DirtPart, min_drop: 6, max_drop: 8, chance: 1.0 }, RandomDrop { item: ItemType::GrassPart, min_drop: 1, max_drop: 2, chance: 1.0 }], has_drop_list: true, hardness: 12, max_stack: 32, is_solid: true, tilled_variant: Some(crate::blocks::FROZEN_DIRT), tilled_drop_items: &[RandomDrop { item: ItemType::GrassPart, min_drop: 1, max_drop: 2, chance: 1.0 }], has_tilled_drop_list: true },
    BlockDefinition { block_type: crate::blocks::BUBBLE_ICE, name: "Bubble Ice Block", drop_items: &[], has_drop_list: false, hardness: 1, max_stack: 32, is_solid: true, tilled_variant: None, tilled_drop_items: &[], has_tilled_drop_list: false },
    BlockDefinition { block_type: crate::blocks::SEQUOIA_BOARDS, name: "Sequoia Boards Block", drop_items: &[RandomDrop { item: ItemType::SequoiaBoardsBlock, min_drop: 1, max_drop: 1, chance: 1.0 }], has_drop_list: true, hardness: 16, max_stack: 32, is_solid: true, tilled_variant: None, tilled_drop_items: &[], has_tilled_drop_list: false },
    BlockDefinition { block_type: crate::blocks::ROWAN_BOARDS, name: "Rowan Boards Block", drop_items: &[RandomDrop { item: ItemType::RowanBoardsBlock, min_drop: 1, max_drop: 1, chance: 1.0 }], has_drop_list: true, hardness: 12, max_stack: 32, is_solid: true, tilled_variant: None, tilled_drop_items: &[], has_tilled_drop_list: false },
    BlockDefinition { block_type: crate::blocks::SEA_BUCHTHORN_BOARDS, name: "Sea-Buchthorn Boards", drop_items: &[RandomDrop { item: ItemType::SeaBuchthornBoards, min_drop: 1, max_drop: 1, chance: 1.0 }], has_drop_list: true, hardness: 10, max_stack: 32, is_solid: true, tilled_variant: None, tilled_drop_items: &[], has_tilled_drop_list: false },
    BlockDefinition { block_type: crate::blocks::QUARTZ_BRICKS, name: "Quartz Bricks Block", drop_items: &[RandomDrop { item: ItemType::Quartz, min_drop: 6, max_drop: 6, chance: 1.0 }], has_drop_list: true, hardness: 8, max_stack: 32, is_solid: true, tilled_variant: None, tilled_drop_items: &[], has_tilled_drop_list: false },
];
// @@GENERATED-END

/// `BlockDatabase.TryGet`.
pub fn try_get(block: i32) -> Option<&'static BlockDefinition> {
    BLOCK_DEFINITIONS.iter().find(|d| d.block_type as i32 == block)
}

/// `BlockDatabase.Get` (panics where C# throws KeyNotFound).
pub fn get(block: i32) -> &'static BlockDefinition {
    try_get(block).expect("BlockDatabase.Get: unknown block type")
}

impl BlockDefinition {
    /// Drops used when the block is tilled (`TilledDropItems`), if the block has a tilled variant.
    pub fn tilled_drops(&self) -> &'static [RandomDrop] {
        self.tilled_drop_items
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blocks::*;

    #[test]
    fn count_and_solidity() {
        assert_eq!(BLOCK_DEFINITION_COUNT, 21);
        assert_eq!(BLOCK_DEFINITIONS.len(), 21);
        for b in 0..=QUARTZ_BRICKS {
            let d = get(b as i32);
            assert_eq!(d.is_solid, is_solid(b), "block {b}");
        }
        assert!(try_get(NONE).is_none());
        if let Ok(s) = std::fs::read_to_string(r"S:\UNITY\Projects\_OldProjects\IsLands-Multiplayer\Assets\Project\Code\Systems\World\Blocks\BlockDataBase.cs") {
            assert_eq!(s.matches("new BlockDefinition(").count(), BLOCK_DEFINITIONS.len());
        }
    }

    #[test]
    fn samples() {
        let g = get(GRASS as i32);
        assert_eq!(g.name, "Grass");
        assert_eq!(g.hardness, 6);
        assert_eq!(g.max_stack, 16);
        assert_eq!(g.tilled_variant, Some(DIRT));
        assert_eq!(g.drop_items.len(), 2);
        assert_eq!(g.drop_items[0], RandomDrop::new_range(ItemType::DirtPart, 6, 8));
        assert_eq!(g.drop_items[1], RandomDrop::new_range(ItemType::GrassPart, 1, 2));
        assert_eq!(g.tilled_drop_items, &[RandomDrop::new_range(ItemType::GrassPart, 1, 2)][..]);

        let d = get(DIRT as i32);
        assert_eq!(d.hardness, 4);
        assert_eq!(d.max_stack, 32);
        assert_eq!(d.tilled_variant, Some(TILLED_DIRT));
        assert!(d.tilled_drop_items.is_empty());

        let s = get(STONE as i32);
        assert_eq!(s.hardness, 15);
        assert_eq!(s.tilled_variant, None);

        let ff = get(FOREST_FLOOR as i32);
        assert_eq!(ff.max_stack, 24);
        assert_eq!(ff.drop_items.len(), 3);
        assert_eq!(ff.drop_items[1], RandomDrop::new_range(ItemType::Stick, 0, 2));
        assert_eq!(ff.tilled_drop_items.len(), 2);

        assert_eq!(get(OAK_BOARDS as i32).drop_items, &[RandomDrop::new_count(ItemType::OakBoardsBlock, 1)][..]);
        assert_eq!(get(BRICK_BLOCK as i32).hardness, 16);
        assert_eq!(get(BRICK_BLOCK as i32).drop_items, &[RandomDrop::new_count(ItemType::Brick, 6)][..]);
        let ice = get(BUBBLE_ICE as i32);
        assert!(!ice.has_drop_list);
        assert_eq!(ice.hardness, 1);
        assert_eq!(get(QUARTZ_BRICKS as i32).drop_items, &[RandomDrop::new_count(ItemType::Quartz, 6)][..]);
        assert_eq!(get(QUARTZ_BRICKS as i32).hardness, 8);
        assert_eq!(get(SEA_BUCHTHORN_BOARDS as i32).name, "Sea-Buchthorn Boards");
        assert_eq!(get(SEA_BUCHTHORN_BOARDS as i32).drop_items[0].item, ItemType::SeaBuchthornBoards);
        assert_eq!(get(FROZEN_GRASS as i32).tilled_variant, Some(FROZEN_DIRT));
        assert_eq!(get(TAIGA_GRASS as i32).hardness, 10);
        assert_eq!(get(AIR as i32).hardness, 0);
        assert!(!get(AIR as i32).is_solid);
        assert!(get(AIR as i32).drop_items.is_empty());
    }

    #[test]
    fn drop_counts() {
        let r = RandomDrop::new_range(ItemType::DirtPart, 6, 10);
        assert_eq!(r.get_count(|a, b| b, || 0), 10);
        assert_eq!(RandomDrop::new_count(ItemType::Brick, 6).get_count(|_, _| 0, || 0), 6);
        let r2 = RandomDrop::new_range(ItemType::Stick, 2, 0);
        assert_eq!((r2.min_drop, r2.max_drop), (0, 2));
        assert_eq!(splitmix64(0), 0xE220A8397B1DCDAF);
    }
}
