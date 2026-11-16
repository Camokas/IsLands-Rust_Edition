//! Port of `Code/Gameplay/Items/ItemsDataBase.cs` (+ `Systems/Tools/ToolDataBase.cs`):
//! the `ItemType` enum (identical numeric ids), every `ItemDefinition` (generated from the C# source),
//! the lookups, the stack-limit rules and the tool abilities.
//!
//! The English `Name` strings of the C# source are the item "display name keys" (they are also what
//! `ItemsDataBase.Get(string)` matches on); they are kept verbatim in `ItemDefinition::name`.

// ------------------------------------------------------------------ small enums

/// `ToolsDataBase.ToolType`.
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ToolType {
    None = -1,
    Hand = 0,
    Pickaxe = 1,
    Axe = 2,
    Shovel = 3,
}

/// `ToolsDataBase.Tool` (ids are the implicit 0.. values of the C# enum).
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tool {
    Hand = 0,
    StoneAxe = 1,
    StonePickaxe = 2,
    StoneShovel = 3,
    IronAxe = 4,
    IronPickaxe = 5,
    IronShovel = 6,
}

/// `ToolDefinition`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToolDefinition {
    pub tool_type: ToolType,
    pub extractable_ability: f32,
    pub name: &'static str,
}

/// `ToolsDataBase.definitions` in C# insertion order.
pub static TOOL_DEFINITIONS: [(Tool, ToolDefinition); 7] = [
    (Tool::Hand, ToolDefinition { tool_type: ToolType::Hand, extractable_ability: 1.0, name: "Hand" }),
    (Tool::StoneAxe, ToolDefinition { tool_type: ToolType::Axe, extractable_ability: 6.0, name: "Stone Axe" }),
    (Tool::StonePickaxe, ToolDefinition { tool_type: ToolType::Pickaxe, extractable_ability: 4.0, name: "Stone Pickaxe" }),
    (Tool::StoneShovel, ToolDefinition { tool_type: ToolType::Shovel, extractable_ability: 2.5, name: "Stone Shovel" }),
    (Tool::IronAxe, ToolDefinition { tool_type: ToolType::Axe, extractable_ability: 12.0, name: "Iron Axe" }),
    (Tool::IronPickaxe, ToolDefinition { tool_type: ToolType::Pickaxe, extractable_ability: 8.0, name: "Iron Pickaxe" }),
    (Tool::IronShovel, ToolDefinition { tool_type: ToolType::Shovel, extractable_ability: 5.0, name: "Iron Shovel" }),
];

/// `ToolsDataBase.Get(Tool)`.
pub fn tool_get(tool: Tool) -> ToolDefinition {
    TOOL_DEFINITIONS[tool as usize].1
}

/// `ToolsDataBase.TryGetByType`: FIRST definition (insertion order) whose type matches
/// (so `Axe` resolves to the Stone Axe, `Pickaxe` to the Stone Pickaxe...).
pub fn tool_try_get_by_type(t: ToolType) -> Option<ToolDefinition> {
    TOOL_DEFINITIONS.iter().find(|(_, d)| d.tool_type == t).map(|(_, d)| *d)
}

/// `ToolsDataBase.GetAbility(Tool)`.
pub fn tool_ability(tool: Tool) -> f32 {
    tool_get(tool).extractable_ability
}

/// `ToolsDataBase.GetAbility(ToolType)`.
pub fn tool_ability_by_type(t: ToolType) -> f32 {
    match tool_try_get_by_type(t) {
        Some(d) => d.extractable_ability,
        None => 1.0,
    }
}

/// `ToolsDataBase.GetAbility(in ItemDefinition)`.
pub fn tool_ability_for_item(def: &ItemDefinition) -> f32 {
    if def.class == ItemClass::Tool && def.tool_type != ToolType::Hand {
        tool_ability(def.tool_id)
    } else {
        1.0
    }
}

/// `ItemsDataBase.ItemClass`.
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ItemClass {
    None = -1,
    Item = 0,
    Block = 1,
    Tool = 2,
}

/// `PlaceMode`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PlaceMode {
    None,
    Block,
    Entity,
    Edible,
}

/// `ItemRmbAction`.
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ItemRmbAction {
    None = 0,
    TillSoil = 1,
}

/// `ItemDefinition.CreativeGroup`.
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CreativeGroup {
    None = 0,
    Blocks = 1,
    Materials = 2,
    Tools = 3,
    Workplaces = 4,
    Food = 5,
    Flora = 6,
    Misc = 7,
}

/// `ItemDefinition` (C# struct). `appropriate_block` holds BlockType ids (`-1` = `BlockType.None`).
/// `cook_result` is the raw `(int)CookResult` (0 = cannot be cooked).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ItemDefinition {
    pub appropriate_block: Option<&'static [i32]>,
    /// `ItemDefinition.Type` (note: in two C# entries this differs from the dictionary key).
    pub item_type: ItemType,
    pub class: ItemClass,
    pub tool_type: ToolType,
    pub tool_id: Tool,
    pub durability: i32,
    pub name: &'static str,
    pub max_stack: i32,
    pub atlas_pos: (i32, i32),
    pub tools: Option<&'static [ToolType]>,
    pub combustibility: f32,
    pub light_intensity: f32,
    pub light_range: f32,
    pub warming: bool,
    pub place: PlaceMode,
    pub satiety: i32,
    pub cook_result: i32,
    pub refractory_level: i32,
    pub entity_id: Option<&'static str>,
    pub show_in_creative: bool,
    pub cr_group: CreativeGroup,
    pub right_click_action: ItemRmbAction,
    pub fertilize_seconds: f32,
    pub extra_slots: i32,
}

impl ItemDefinition {
    /// `CanBeCooked()`.
    pub fn can_be_cooked(&self) -> bool {
        self.cook_result != 0
    }
    /// `ItemDefExt.IsPlaceable`.
    pub fn is_placeable(&self) -> bool {
        self.place != PlaceMode::None
    }
    /// `ItemDefExt.PlacesAsBlock`.
    pub fn places_as_block(&self) -> bool {
        self.place == PlaceMode::Block
    }
    /// `ItemDefExt.PlacesAsEntity`.
    pub fn places_as_entity(&self) -> bool {
        self.place == PlaceMode::Entity
    }
    /// `ItemDefExt.IsFuel`.
    pub fn is_fuel(&self) -> bool {
        self.combustibility > 0.0
    }
    /// `ItemDefExt.GetStackLimit` (= `ItemStackRules.Resolve`).
    pub fn get_stack_limit(&self) -> i32 {
        item_stack_resolve(self)
    }
    /// `ApproppriateBlock != null && Contains(block)`.
    pub fn appropriate_for_block(&self, block: i32) -> bool {
        match self.appropriate_block {
            Some(l) => l.contains(&block),
            None => false,
        }
    }
    /// `Tools != null && Contains(tool)`.
    pub fn has_tool(&self, tool: ToolType) -> bool {
        match self.tools {
            Some(l) => l.contains(&tool),
            None => false,
        }
    }
}

// @@GENERATED-BEGIN (by scratch gen.py from the C# source; do not edit by hand)
pub const ITEM_TYPE_COUNT: usize = 159;
pub const DEFINITION_COUNT: usize = 159;
/// ItemsDataBase.ItemType (identical numeric ids).
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ItemType {
    BlocksGroup = 0,
    ToolsGroup = 10,
    WorkplacesGroup = 20,
    FoodGroup = 30,
    MaterialsGroup = 40,
    FloraGroup = 70,
    DirtBlock = 1,
    DirtMuchBlocks = 11,
    DirtPart = 2,
    DirtMuchParts = 12,
    GrassBlock = 41,
    GrassMuchBlocks = 51,
    GrassPart = 42,
    GrassMuchParts = 52,
    StrawPart = 43,
    StrawMuchParts = 53,
    StoneBlock = 21,
    StoneMuchBlocks = 31,
    StonePart = 22,
    StoneMuchParts = 32,
    SandBlock = 131,
    SandMuchBlocks = 141,
    SandPart = 132,
    SandMuchParts = 142,
    ForestFloorBlock = 61,
    ForestFloorMuchBlocks = 71,
    OakBoardsBlock = 111,
    MuchOakBoardsBlocks = 121,
    OakBoards = 112,
    MuchOakBoards = 122,
    Stick = 82,
    MuchSticks = 92,
    StoneAxe = 102,
    StonePickaxe = 103,
    StoneShovel = 104,
    CactusNeedles = 152,
    MuchCactusNeedles = 162,
    CactusPulp = 172,
    MuchCactusPulp = 182,
    Campfire = 192,
    RabbitMeat = 202,
    MuchRabbitMeat = 212,
    RoastRabbitMeat = 222,
    MuchRoastRabbitMeat = 232,
    Coal = 242,
    MuchCoal = 252,
    ClayBlock = 261,
    ManyClayBlocks = 271,
    Clay = 262,
    MuchClay = 272,
    BrickBlock = 282,
    ManyBrickBlocks = 292,
    Brick = 281,
    ManyBricks = 291,
    BirchBoardsBlock = 301,
    MuchBirchBoardsBlocks = 311,
    BirchBoards = 302,
    MuchBirchBoards = 312,
    TaigaGrassBlock = 321,
    MuchTaigaGrassBlock = 331,
    PineBoardsBlock = 341,
    MuchPineBoardsBlocks = 351,
    PineBoards = 342,
    MuchPineBoards = 352,
    RawPotato = 362,
    LotRawPotato = 372,
    BonfireFriedPotato = 382,
    LotBonfireFriedPotatos = 392,
    BoarMeat = 402,
    LotBoarMeat = 412,
    RoastedBoarMeat = 422,
    LotRoastedBoarMeat = 432,
    ClayOven = 442,
    FrozenDirtBlock = 451,
    FrozenDirtMuchBlocks = 461,
    FrozenStoneBlock = 471,
    FrozenStoneMuchBlocks = 481,
    FrozenGrassBlock = 491,
    FrozenGrassMuchBlocks = 501,
    BubbleIceBlock = 511,
    BubbleIceMuchBlocks = 521,
    SequoiaBoardsBlock = 531,
    MuchSequoiaBoardsBlocks = 541,
    SequoiaBoards = 532,
    MuchSequoiaBoards = 542,
    RowanBoardsBlock = 551,
    MuchRowanBoardsBlocks = 561,
    RowanBoards = 552,
    MuchRowanBoards = 562,
    RowanBerries = 572,
    MuchRowanBerries = 582,
    SeaBuchthornBoardsBlock = 591,
    MuchSeaBuchthornBoardsBlocks = 601,
    SeaBuchthornBoards = 592,
    MuchSeaBuchthornBoards = 602,
    SeaBuchthornBerries = 612,
    MuchSeaBuchthornBerries = 622,
    OakSprout = 632,
    LotOakSprout = 642,
    BirchSprout = 633,
    LotBirchSprout = 643,
    PineSprout = 634,
    LotPineSprout = 644,
    SequoiaSprout = 635,
    LotSequoiaSprout = 645,
    RowanSprout = 636,
    LotRowanSprout = 646,
    SeaBuchthornSprout = 637,
    LotSeaBuchthornSprout = 647,
    Flint = 652,
    LotFlint = 662,
    Rope = 672,
    MuchRope = 687,
    AmberOre = 692,
    LotAmberOre = 707,
    Torch = 717,
    IronOre = 722,
    LotIronOres = 732,
    IronIngor = 742,
    LotIronIngors = 752,
    IronAxe = 106,
    IronPickaxe = 107,
    IronShovel = 108,
    MeadowMushroom = 762,
    ForestCapMushroom = 763,
    BogMushroom = 764,
    FrostMushroom = 765,
    LotMeadowMushrooms = 772,
    LotForestCapMushrooms = 773,
    LotBogMushrooms = 774,
    LotFrostMushrooms = 775,
    Bone = 782,
    LotBones = 792,
    BoneMeal = 802,
    LotBonesMeal = 812,
    BoneNeedle = 822,
    LotBoneNeedles = 832,
    Bag = 842,
    LotBags = 852,
    Pelt = 862,
    MuchPelts = 872,
    Quartz = 882,
    MuchQuartz = 892,
    QuartzBricksBlock = 881,
    MuchQuartzBricksBlocks = 891,
    WormMeat = 902,
    MuchWormMeat = 912,
    RoastedWormMeat = 922,
    MuchRoastedWormMeat = 932,
    SpiderWeb = 942,
    MuchSpiderWeb = 952,
    WolfMeat = 962,
    MuchWolfMeat = 972,
    RoastedWolfMeat = 982,
    MuchRoastedWolfMeat = 992,
    AssembledArmor = 1002,
    LotAssembledArmor = 1012,
    ArmorTable = 1022,
    LotArmorTable = 1032,
}
impl ItemType {
    /// All enum members in C# declaration order.
    pub const ALL: [ItemType; 159] = [ItemType::BlocksGroup, ItemType::ToolsGroup, ItemType::WorkplacesGroup, ItemType::FoodGroup, ItemType::MaterialsGroup, ItemType::FloraGroup, ItemType::DirtBlock, ItemType::DirtMuchBlocks, ItemType::DirtPart, ItemType::DirtMuchParts, ItemType::GrassBlock, ItemType::GrassMuchBlocks, ItemType::GrassPart, ItemType::GrassMuchParts, ItemType::StrawPart, ItemType::StrawMuchParts, ItemType::StoneBlock, ItemType::StoneMuchBlocks, ItemType::StonePart, ItemType::StoneMuchParts, ItemType::SandBlock, ItemType::SandMuchBlocks, ItemType::SandPart, ItemType::SandMuchParts, ItemType::ForestFloorBlock, ItemType::ForestFloorMuchBlocks, ItemType::OakBoardsBlock, ItemType::MuchOakBoardsBlocks, ItemType::OakBoards, ItemType::MuchOakBoards, ItemType::Stick, ItemType::MuchSticks, ItemType::StoneAxe, ItemType::StonePickaxe, ItemType::StoneShovel, ItemType::CactusNeedles, ItemType::MuchCactusNeedles, ItemType::CactusPulp, ItemType::MuchCactusPulp, ItemType::Campfire, ItemType::RabbitMeat, ItemType::MuchRabbitMeat, ItemType::RoastRabbitMeat, ItemType::MuchRoastRabbitMeat, ItemType::Coal, ItemType::MuchCoal, ItemType::ClayBlock, ItemType::ManyClayBlocks, ItemType::Clay, ItemType::MuchClay, ItemType::BrickBlock, ItemType::ManyBrickBlocks, ItemType::Brick, ItemType::ManyBricks, ItemType::BirchBoardsBlock, ItemType::MuchBirchBoardsBlocks, ItemType::BirchBoards, ItemType::MuchBirchBoards, ItemType::TaigaGrassBlock, ItemType::MuchTaigaGrassBlock, ItemType::PineBoardsBlock, ItemType::MuchPineBoardsBlocks, ItemType::PineBoards, ItemType::MuchPineBoards, ItemType::RawPotato, ItemType::LotRawPotato, ItemType::BonfireFriedPotato, ItemType::LotBonfireFriedPotatos, ItemType::BoarMeat, ItemType::LotBoarMeat, ItemType::RoastedBoarMeat, ItemType::LotRoastedBoarMeat, ItemType::ClayOven, ItemType::FrozenDirtBlock, ItemType::FrozenDirtMuchBlocks, ItemType::FrozenStoneBlock, ItemType::FrozenStoneMuchBlocks, ItemType::FrozenGrassBlock, ItemType::FrozenGrassMuchBlocks, ItemType::BubbleIceBlock, ItemType::BubbleIceMuchBlocks, ItemType::SequoiaBoardsBlock, ItemType::MuchSequoiaBoardsBlocks, ItemType::SequoiaBoards, ItemType::MuchSequoiaBoards, ItemType::RowanBoardsBlock, ItemType::MuchRowanBoardsBlocks, ItemType::RowanBoards, ItemType::MuchRowanBoards, ItemType::RowanBerries, ItemType::MuchRowanBerries, ItemType::SeaBuchthornBoardsBlock, ItemType::MuchSeaBuchthornBoardsBlocks, ItemType::SeaBuchthornBoards, ItemType::MuchSeaBuchthornBoards, ItemType::SeaBuchthornBerries, ItemType::MuchSeaBuchthornBerries, ItemType::OakSprout, ItemType::LotOakSprout, ItemType::BirchSprout, ItemType::LotBirchSprout, ItemType::PineSprout, ItemType::LotPineSprout, ItemType::SequoiaSprout, ItemType::LotSequoiaSprout, ItemType::RowanSprout, ItemType::LotRowanSprout, ItemType::SeaBuchthornSprout, ItemType::LotSeaBuchthornSprout, ItemType::Flint, ItemType::LotFlint, ItemType::Rope, ItemType::MuchRope, ItemType::AmberOre, ItemType::LotAmberOre, ItemType::Torch, ItemType::IronOre, ItemType::LotIronOres, ItemType::IronIngor, ItemType::LotIronIngors, ItemType::IronAxe, ItemType::IronPickaxe, ItemType::IronShovel, ItemType::MeadowMushroom, ItemType::ForestCapMushroom, ItemType::BogMushroom, ItemType::FrostMushroom, ItemType::LotMeadowMushrooms, ItemType::LotForestCapMushrooms, ItemType::LotBogMushrooms, ItemType::LotFrostMushrooms, ItemType::Bone, ItemType::LotBones, ItemType::BoneMeal, ItemType::LotBonesMeal, ItemType::BoneNeedle, ItemType::LotBoneNeedles, ItemType::Bag, ItemType::LotBags, ItemType::Pelt, ItemType::MuchPelts, ItemType::Quartz, ItemType::MuchQuartz, ItemType::QuartzBricksBlock, ItemType::MuchQuartzBricksBlocks, ItemType::WormMeat, ItemType::MuchWormMeat, ItemType::RoastedWormMeat, ItemType::MuchRoastedWormMeat, ItemType::SpiderWeb, ItemType::MuchSpiderWeb, ItemType::WolfMeat, ItemType::MuchWolfMeat, ItemType::RoastedWolfMeat, ItemType::MuchRoastedWolfMeat, ItemType::AssembledArmor, ItemType::LotAssembledArmor, ItemType::ArmorTable, ItemType::LotArmorTable];
    /// `(ItemType)index` for a defined member; None if the id is not an enum member.
    pub fn from_i32(v: i32) -> Option<ItemType> {
        match v {
            0 => Some(ItemType::BlocksGroup),
            10 => Some(ItemType::ToolsGroup),
            20 => Some(ItemType::WorkplacesGroup),
            30 => Some(ItemType::FoodGroup),
            40 => Some(ItemType::MaterialsGroup),
            70 => Some(ItemType::FloraGroup),
            1 => Some(ItemType::DirtBlock),
            11 => Some(ItemType::DirtMuchBlocks),
            2 => Some(ItemType::DirtPart),
            12 => Some(ItemType::DirtMuchParts),
            41 => Some(ItemType::GrassBlock),
            51 => Some(ItemType::GrassMuchBlocks),
            42 => Some(ItemType::GrassPart),
            52 => Some(ItemType::GrassMuchParts),
            43 => Some(ItemType::StrawPart),
            53 => Some(ItemType::StrawMuchParts),
            21 => Some(ItemType::StoneBlock),
            31 => Some(ItemType::StoneMuchBlocks),
            22 => Some(ItemType::StonePart),
            32 => Some(ItemType::StoneMuchParts),
            131 => Some(ItemType::SandBlock),
            141 => Some(ItemType::SandMuchBlocks),
            132 => Some(ItemType::SandPart),
            142 => Some(ItemType::SandMuchParts),
            61 => Some(ItemType::ForestFloorBlock),
            71 => Some(ItemType::ForestFloorMuchBlocks),
            111 => Some(ItemType::OakBoardsBlock),
            121 => Some(ItemType::MuchOakBoardsBlocks),
            112 => Some(ItemType::OakBoards),
            122 => Some(ItemType::MuchOakBoards),
            82 => Some(ItemType::Stick),
            92 => Some(ItemType::MuchSticks),
            102 => Some(ItemType::StoneAxe),
            103 => Some(ItemType::StonePickaxe),
            104 => Some(ItemType::StoneShovel),
            152 => Some(ItemType::CactusNeedles),
            162 => Some(ItemType::MuchCactusNeedles),
            172 => Some(ItemType::CactusPulp),
            182 => Some(ItemType::MuchCactusPulp),
            192 => Some(ItemType::Campfire),
            202 => Some(ItemType::RabbitMeat),
            212 => Some(ItemType::MuchRabbitMeat),
            222 => Some(ItemType::RoastRabbitMeat),
            232 => Some(ItemType::MuchRoastRabbitMeat),
            242 => Some(ItemType::Coal),
            252 => Some(ItemType::MuchCoal),
            261 => Some(ItemType::ClayBlock),
            271 => Some(ItemType::ManyClayBlocks),
            262 => Some(ItemType::Clay),
            272 => Some(ItemType::MuchClay),
            282 => Some(ItemType::BrickBlock),
            292 => Some(ItemType::ManyBrickBlocks),
            281 => Some(ItemType::Brick),
            291 => Some(ItemType::ManyBricks),
            301 => Some(ItemType::BirchBoardsBlock),
            311 => Some(ItemType::MuchBirchBoardsBlocks),
            302 => Some(ItemType::BirchBoards),
            312 => Some(ItemType::MuchBirchBoards),
            321 => Some(ItemType::TaigaGrassBlock),
            331 => Some(ItemType::MuchTaigaGrassBlock),
            341 => Some(ItemType::PineBoardsBlock),
            351 => Some(ItemType::MuchPineBoardsBlocks),
            342 => Some(ItemType::PineBoards),
            352 => Some(ItemType::MuchPineBoards),
            362 => Some(ItemType::RawPotato),
            372 => Some(ItemType::LotRawPotato),
            382 => Some(ItemType::BonfireFriedPotato),
            392 => Some(ItemType::LotBonfireFriedPotatos),
            402 => Some(ItemType::BoarMeat),
            412 => Some(ItemType::LotBoarMeat),
            422 => Some(ItemType::RoastedBoarMeat),
            432 => Some(ItemType::LotRoastedBoarMeat),
            442 => Some(ItemType::ClayOven),
            451 => Some(ItemType::FrozenDirtBlock),
            461 => Some(ItemType::FrozenDirtMuchBlocks),
            471 => Some(ItemType::FrozenStoneBlock),
            481 => Some(ItemType::FrozenStoneMuchBlocks),
            491 => Some(ItemType::FrozenGrassBlock),
            501 => Some(ItemType::FrozenGrassMuchBlocks),
            511 => Some(ItemType::BubbleIceBlock),
            521 => Some(ItemType::BubbleIceMuchBlocks),
            531 => Some(ItemType::SequoiaBoardsBlock),
            541 => Some(ItemType::MuchSequoiaBoardsBlocks),
            532 => Some(ItemType::SequoiaBoards),
            542 => Some(ItemType::MuchSequoiaBoards),
            551 => Some(ItemType::RowanBoardsBlock),
            561 => Some(ItemType::MuchRowanBoardsBlocks),
            552 => Some(ItemType::RowanBoards),
            562 => Some(ItemType::MuchRowanBoards),
            572 => Some(ItemType::RowanBerries),
            582 => Some(ItemType::MuchRowanBerries),
            591 => Some(ItemType::SeaBuchthornBoardsBlock),
            601 => Some(ItemType::MuchSeaBuchthornBoardsBlocks),
            592 => Some(ItemType::SeaBuchthornBoards),
            602 => Some(ItemType::MuchSeaBuchthornBoards),
            612 => Some(ItemType::SeaBuchthornBerries),
            622 => Some(ItemType::MuchSeaBuchthornBerries),
            632 => Some(ItemType::OakSprout),
            642 => Some(ItemType::LotOakSprout),
            633 => Some(ItemType::BirchSprout),
            643 => Some(ItemType::LotBirchSprout),
            634 => Some(ItemType::PineSprout),
            644 => Some(ItemType::LotPineSprout),
            635 => Some(ItemType::SequoiaSprout),
            645 => Some(ItemType::LotSequoiaSprout),
            636 => Some(ItemType::RowanSprout),
            646 => Some(ItemType::LotRowanSprout),
            637 => Some(ItemType::SeaBuchthornSprout),
            647 => Some(ItemType::LotSeaBuchthornSprout),
            652 => Some(ItemType::Flint),
            662 => Some(ItemType::LotFlint),
            672 => Some(ItemType::Rope),
            687 => Some(ItemType::MuchRope),
            692 => Some(ItemType::AmberOre),
            707 => Some(ItemType::LotAmberOre),
            717 => Some(ItemType::Torch),
            722 => Some(ItemType::IronOre),
            732 => Some(ItemType::LotIronOres),
            742 => Some(ItemType::IronIngor),
            752 => Some(ItemType::LotIronIngors),
            106 => Some(ItemType::IronAxe),
            107 => Some(ItemType::IronPickaxe),
            108 => Some(ItemType::IronShovel),
            762 => Some(ItemType::MeadowMushroom),
            763 => Some(ItemType::ForestCapMushroom),
            764 => Some(ItemType::BogMushroom),
            765 => Some(ItemType::FrostMushroom),
            772 => Some(ItemType::LotMeadowMushrooms),
            773 => Some(ItemType::LotForestCapMushrooms),
            774 => Some(ItemType::LotBogMushrooms),
            775 => Some(ItemType::LotFrostMushrooms),
            782 => Some(ItemType::Bone),
            792 => Some(ItemType::LotBones),
            802 => Some(ItemType::BoneMeal),
            812 => Some(ItemType::LotBonesMeal),
            822 => Some(ItemType::BoneNeedle),
            832 => Some(ItemType::LotBoneNeedles),
            842 => Some(ItemType::Bag),
            852 => Some(ItemType::LotBags),
            862 => Some(ItemType::Pelt),
            872 => Some(ItemType::MuchPelts),
            882 => Some(ItemType::Quartz),
            892 => Some(ItemType::MuchQuartz),
            881 => Some(ItemType::QuartzBricksBlock),
            891 => Some(ItemType::MuchQuartzBricksBlocks),
            902 => Some(ItemType::WormMeat),
            912 => Some(ItemType::MuchWormMeat),
            922 => Some(ItemType::RoastedWormMeat),
            932 => Some(ItemType::MuchRoastedWormMeat),
            942 => Some(ItemType::SpiderWeb),
            952 => Some(ItemType::MuchSpiderWeb),
            962 => Some(ItemType::WolfMeat),
            972 => Some(ItemType::MuchWolfMeat),
            982 => Some(ItemType::RoastedWolfMeat),
            992 => Some(ItemType::MuchRoastedWolfMeat),
            1002 => Some(ItemType::AssembledArmor),
            1012 => Some(ItemType::LotAssembledArmor),
            1022 => Some(ItemType::ArmorTable),
            1032 => Some(ItemType::LotArmorTable),
            _ => None,
        }
    }
    /// C# `ItemType.ToString()`.
    pub fn as_str(self) -> &'static str {
        match self {
            ItemType::BlocksGroup => "BlocksGroup",
            ItemType::ToolsGroup => "ToolsGroup",
            ItemType::WorkplacesGroup => "WorkplacesGroup",
            ItemType::FoodGroup => "FoodGroup",
            ItemType::MaterialsGroup => "MaterialsGroup",
            ItemType::FloraGroup => "FloraGroup",
            ItemType::DirtBlock => "DirtBlock",
            ItemType::DirtMuchBlocks => "DirtMuchBlocks",
            ItemType::DirtPart => "DirtPart",
            ItemType::DirtMuchParts => "DirtMuchParts",
            ItemType::GrassBlock => "GrassBlock",
            ItemType::GrassMuchBlocks => "GrassMuchBlocks",
            ItemType::GrassPart => "GrassPart",
            ItemType::GrassMuchParts => "GrassMuchParts",
            ItemType::StrawPart => "StrawPart",
            ItemType::StrawMuchParts => "StrawMuchParts",
            ItemType::StoneBlock => "StoneBlock",
            ItemType::StoneMuchBlocks => "StoneMuchBlocks",
            ItemType::StonePart => "StonePart",
            ItemType::StoneMuchParts => "StoneMuchParts",
            ItemType::SandBlock => "SandBlock",
            ItemType::SandMuchBlocks => "SandMuchBlocks",
            ItemType::SandPart => "SandPart",
            ItemType::SandMuchParts => "SandMuchParts",
            ItemType::ForestFloorBlock => "ForestFloorBlock",
            ItemType::ForestFloorMuchBlocks => "ForestFloorMuchBlocks",
            ItemType::OakBoardsBlock => "OakBoardsBlock",
            ItemType::MuchOakBoardsBlocks => "MuchOakBoardsBlocks",
            ItemType::OakBoards => "OakBoards",
            ItemType::MuchOakBoards => "MuchOakBoards",
            ItemType::Stick => "Stick",
            ItemType::MuchSticks => "MuchSticks",
            ItemType::StoneAxe => "StoneAxe",
            ItemType::StonePickaxe => "StonePickaxe",
            ItemType::StoneShovel => "StoneShovel",
            ItemType::CactusNeedles => "CactusNeedles",
            ItemType::MuchCactusNeedles => "MuchCactusNeedles",
            ItemType::CactusPulp => "CactusPulp",
            ItemType::MuchCactusPulp => "MuchCactusPulp",
            ItemType::Campfire => "Campfire",
            ItemType::RabbitMeat => "RabbitMeat",
            ItemType::MuchRabbitMeat => "MuchRabbitMeat",
            ItemType::RoastRabbitMeat => "RoastRabbitMeat",
            ItemType::MuchRoastRabbitMeat => "MuchRoastRabbitMeat",
            ItemType::Coal => "Coal",
            ItemType::MuchCoal => "MuchCoal",
            ItemType::ClayBlock => "ClayBlock",
            ItemType::ManyClayBlocks => "ManyClayBlocks",
            ItemType::Clay => "Clay",
            ItemType::MuchClay => "MuchClay",
            ItemType::BrickBlock => "BrickBlock",
            ItemType::ManyBrickBlocks => "ManyBrickBlocks",
            ItemType::Brick => "Brick",
            ItemType::ManyBricks => "ManyBricks",
            ItemType::BirchBoardsBlock => "BirchBoardsBlock",
            ItemType::MuchBirchBoardsBlocks => "MuchBirchBoardsBlocks",
            ItemType::BirchBoards => "BirchBoards",
            ItemType::MuchBirchBoards => "MuchBirchBoards",
            ItemType::TaigaGrassBlock => "TaigaGrassBlock",
            ItemType::MuchTaigaGrassBlock => "MuchTaigaGrassBlock",
            ItemType::PineBoardsBlock => "PineBoardsBlock",
            ItemType::MuchPineBoardsBlocks => "MuchPineBoardsBlocks",
            ItemType::PineBoards => "PineBoards",
            ItemType::MuchPineBoards => "MuchPineBoards",
            ItemType::RawPotato => "RawPotato",
            ItemType::LotRawPotato => "LotRawPotato",
            ItemType::BonfireFriedPotato => "BonfireFriedPotato",
            ItemType::LotBonfireFriedPotatos => "LotBonfireFriedPotatos",
            ItemType::BoarMeat => "BoarMeat",
            ItemType::LotBoarMeat => "LotBoarMeat",
            ItemType::RoastedBoarMeat => "RoastedBoarMeat",
            ItemType::LotRoastedBoarMeat => "LotRoastedBoarMeat",
            ItemType::ClayOven => "ClayOven",
            ItemType::FrozenDirtBlock => "FrozenDirtBlock",
            ItemType::FrozenDirtMuchBlocks => "FrozenDirtMuchBlocks",
            ItemType::FrozenStoneBlock => "FrozenStoneBlock",
            ItemType::FrozenStoneMuchBlocks => "FrozenStoneMuchBlocks",
            ItemType::FrozenGrassBlock => "FrozenGrassBlock",
            ItemType::FrozenGrassMuchBlocks => "FrozenGrassMuchBlocks",
            ItemType::BubbleIceBlock => "BubbleIceBlock",
            ItemType::BubbleIceMuchBlocks => "BubbleIceMuchBlocks",
            ItemType::SequoiaBoardsBlock => "SequoiaBoardsBlock",
            ItemType::MuchSequoiaBoardsBlocks => "MuchSequoiaBoardsBlocks",
            ItemType::SequoiaBoards => "SequoiaBoards",
            ItemType::MuchSequoiaBoards => "MuchSequoiaBoards",
            ItemType::RowanBoardsBlock => "RowanBoardsBlock",
            ItemType::MuchRowanBoardsBlocks => "MuchRowanBoardsBlocks",
            ItemType::RowanBoards => "RowanBoards",
            ItemType::MuchRowanBoards => "MuchRowanBoards",
            ItemType::RowanBerries => "RowanBerries",
            ItemType::MuchRowanBerries => "MuchRowanBerries",
            ItemType::SeaBuchthornBoardsBlock => "SeaBuchthornBoardsBlock",
            ItemType::MuchSeaBuchthornBoardsBlocks => "MuchSeaBuchthornBoardsBlocks",
            ItemType::SeaBuchthornBoards => "SeaBuchthornBoards",
            ItemType::MuchSeaBuchthornBoards => "MuchSeaBuchthornBoards",
            ItemType::SeaBuchthornBerries => "SeaBuchthornBerries",
            ItemType::MuchSeaBuchthornBerries => "MuchSeaBuchthornBerries",
            ItemType::OakSprout => "OakSprout",
            ItemType::LotOakSprout => "LotOakSprout",
            ItemType::BirchSprout => "BirchSprout",
            ItemType::LotBirchSprout => "LotBirchSprout",
            ItemType::PineSprout => "PineSprout",
            ItemType::LotPineSprout => "LotPineSprout",
            ItemType::SequoiaSprout => "SequoiaSprout",
            ItemType::LotSequoiaSprout => "LotSequoiaSprout",
            ItemType::RowanSprout => "RowanSprout",
            ItemType::LotRowanSprout => "LotRowanSprout",
            ItemType::SeaBuchthornSprout => "SeaBuchthornSprout",
            ItemType::LotSeaBuchthornSprout => "LotSeaBuchthornSprout",
            ItemType::Flint => "Flint",
            ItemType::LotFlint => "LotFlint",
            ItemType::Rope => "Rope",
            ItemType::MuchRope => "MuchRope",
            ItemType::AmberOre => "AmberOre",
            ItemType::LotAmberOre => "LotAmberOre",
            ItemType::Torch => "Torch",
            ItemType::IronOre => "IronOre",
            ItemType::LotIronOres => "LotIronOres",
            ItemType::IronIngor => "IronIngor",
            ItemType::LotIronIngors => "LotIronIngors",
            ItemType::IronAxe => "IronAxe",
            ItemType::IronPickaxe => "IronPickaxe",
            ItemType::IronShovel => "IronShovel",
            ItemType::MeadowMushroom => "MeadowMushroom",
            ItemType::ForestCapMushroom => "ForestCapMushroom",
            ItemType::BogMushroom => "BogMushroom",
            ItemType::FrostMushroom => "FrostMushroom",
            ItemType::LotMeadowMushrooms => "LotMeadowMushrooms",
            ItemType::LotForestCapMushrooms => "LotForestCapMushrooms",
            ItemType::LotBogMushrooms => "LotBogMushrooms",
            ItemType::LotFrostMushrooms => "LotFrostMushrooms",
            ItemType::Bone => "Bone",
            ItemType::LotBones => "LotBones",
            ItemType::BoneMeal => "BoneMeal",
            ItemType::LotBonesMeal => "LotBonesMeal",
            ItemType::BoneNeedle => "BoneNeedle",
            ItemType::LotBoneNeedles => "LotBoneNeedles",
            ItemType::Bag => "Bag",
            ItemType::LotBags => "LotBags",
            ItemType::Pelt => "Pelt",
            ItemType::MuchPelts => "MuchPelts",
            ItemType::Quartz => "Quartz",
            ItemType::MuchQuartz => "MuchQuartz",
            ItemType::QuartzBricksBlock => "QuartzBricksBlock",
            ItemType::MuchQuartzBricksBlocks => "MuchQuartzBricksBlocks",
            ItemType::WormMeat => "WormMeat",
            ItemType::MuchWormMeat => "MuchWormMeat",
            ItemType::RoastedWormMeat => "RoastedWormMeat",
            ItemType::MuchRoastedWormMeat => "MuchRoastedWormMeat",
            ItemType::SpiderWeb => "SpiderWeb",
            ItemType::MuchSpiderWeb => "MuchSpiderWeb",
            ItemType::WolfMeat => "WolfMeat",
            ItemType::MuchWolfMeat => "MuchWolfMeat",
            ItemType::RoastedWolfMeat => "RoastedWolfMeat",
            ItemType::MuchRoastedWolfMeat => "MuchRoastedWolfMeat",
            ItemType::AssembledArmor => "AssembledArmor",
            ItemType::LotAssembledArmor => "LotAssembledArmor",
            ItemType::ArmorTable => "ArmorTable",
            ItemType::LotArmorTable => "LotArmorTable",
        }
    }
}

/// `ItemsDataBase.definitions` in C# dictionary insertion (= iteration) order. Key is the dictionary key (which, in two C# entries,
/// differs from `ItemDefinition::item_type` - this is faithful to the source).
pub static DEFINITIONS: [(ItemType, ItemDefinition); 159] = [
    (ItemType::BlocksGroup, ItemDefinition { appropriate_block: Some(&[-1]), item_type: ItemType::BlocksGroup, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Blocks Group", max_stack: -1, atlas_pos: (0, 0), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::ToolsGroup, ItemDefinition { appropriate_block: Some(&[-1]), item_type: ItemType::ToolsGroup, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Tools Group", max_stack: -1, atlas_pos: (1, 0), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::WorkplacesGroup, ItemDefinition { appropriate_block: Some(&[-1]), item_type: ItemType::WorkplacesGroup, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Workplaces Group", max_stack: -1, atlas_pos: (2, 0), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::FoodGroup, ItemDefinition { appropriate_block: Some(&[-1]), item_type: ItemType::FoodGroup, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Food Group", max_stack: -1, atlas_pos: (3, 0), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::MaterialsGroup, ItemDefinition { appropriate_block: Some(&[-1]), item_type: ItemType::MaterialsGroup, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Materials Group", max_stack: -1, atlas_pos: (4, 0), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::FloraGroup, ItemDefinition { appropriate_block: Some(&[-1]), item_type: ItemType::FloraGroup, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Flora Group", max_stack: -1, atlas_pos: (7, 0), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::GrassBlock, ItemDefinition { appropriate_block: Some(&[crate::blocks::GRASS as i32]), item_type: ItemType::GrassBlock, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Grass Block", max_stack: 32, atlas_pos: (4, 1), tools: Some(&[ToolType::Hand, ToolType::Shovel]), combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::Block, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Blocks, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::GrassMuchBlocks, ItemDefinition { appropriate_block: None, item_type: ItemType::GrassMuchBlocks, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Much Grass Block", max_stack: -1, atlas_pos: (5, 1), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::GrassPart, ItemDefinition { appropriate_block: None, item_type: ItemType::GrassPart, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Grass", max_stack: 64, atlas_pos: (4, 2), tools: None, combustibility: 0.1f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Materials, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::GrassMuchParts, ItemDefinition { appropriate_block: None, item_type: ItemType::GrassMuchParts, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Grass Much Part", max_stack: -1, atlas_pos: (5, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::DirtBlock, ItemDefinition { appropriate_block: Some(&[crate::blocks::DIRT as i32]), item_type: ItemType::DirtBlock, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Dirt Block", max_stack: 32, atlas_pos: (0, 1), tools: Some(&[ToolType::Hand, ToolType::Shovel]), combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::Block, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Blocks, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::DirtMuchBlocks, ItemDefinition { appropriate_block: None, item_type: ItemType::DirtMuchBlocks, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Dirt Much Block", max_stack: -1, atlas_pos: (1, 1), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::DirtPart, ItemDefinition { appropriate_block: None, item_type: ItemType::DirtPart, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Dirt Part", max_stack: 64, atlas_pos: (0, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Materials, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::DirtMuchParts, ItemDefinition { appropriate_block: None, item_type: ItemType::DirtMuchParts, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Dirt Much Part", max_stack: -1, atlas_pos: (1, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::StoneBlock, ItemDefinition { appropriate_block: Some(&[crate::blocks::STONE as i32]), item_type: ItemType::StoneBlock, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Stone Block", max_stack: 32, atlas_pos: (2, 1), tools: Some(&[ToolType::Pickaxe]), combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::Block, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Blocks, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::StoneMuchBlocks, ItemDefinition { appropriate_block: None, item_type: ItemType::StoneMuchBlocks, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Stone Much Block", max_stack: -1, atlas_pos: (3, 1), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::StonePart, ItemDefinition { appropriate_block: None, item_type: ItemType::StonePart, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Stone Part", max_stack: 64, atlas_pos: (2, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Materials, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::StoneMuchParts, ItemDefinition { appropriate_block: None, item_type: ItemType::StoneMuchParts, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Stone Much Part", max_stack: -1, atlas_pos: (3, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::SandBlock, ItemDefinition { appropriate_block: Some(&[crate::blocks::SAND as i32]), item_type: ItemType::SandBlock, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Sand Block", max_stack: 32, atlas_pos: (13, 1), tools: Some(&[ToolType::Hand, ToolType::Shovel]), combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::Block, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Blocks, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::SandMuchBlocks, ItemDefinition { appropriate_block: None, item_type: ItemType::SandMuchBlocks, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Sand Much Block", max_stack: -1, atlas_pos: (14, 1), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::SandPart, ItemDefinition { appropriate_block: None, item_type: ItemType::SandPart, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Sand Part", max_stack: 64, atlas_pos: (13, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Materials, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::SandMuchParts, ItemDefinition { appropriate_block: None, item_type: ItemType::StoneMuchParts, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Sand Much Part", max_stack: -1, atlas_pos: (14, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::ForestFloorBlock, ItemDefinition { appropriate_block: Some(&[crate::blocks::FOREST_FLOOR as i32]), item_type: ItemType::ForestFloorBlock, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Forest Floor Block", max_stack: 32, atlas_pos: (6, 1), tools: Some(&[ToolType::Hand, ToolType::Shovel]), combustibility: 2.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::Block, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Blocks, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::ForestFloorMuchBlocks, ItemDefinition { appropriate_block: None, item_type: ItemType::ForestFloorMuchBlocks, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Forest Floor Much Block", max_stack: -1, atlas_pos: (7, 1), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::OakBoards, ItemDefinition { appropriate_block: Some(&[crate::blocks::OAK_BOARDS as i32]), item_type: ItemType::OakBoards, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Oak Board", max_stack: 64, atlas_pos: (11, 2), tools: Some(&[ToolType::Hand, ToolType::Axe]), combustibility: 1.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Materials, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::MuchOakBoards, ItemDefinition { appropriate_block: None, item_type: ItemType::MuchOakBoards, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Much Oak Boards", max_stack: -1, atlas_pos: (12, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::OakBoardsBlock, ItemDefinition { appropriate_block: Some(&[crate::blocks::OAK_BOARDS as i32]), item_type: ItemType::OakBoardsBlock, class: ItemClass::Block, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Oak Boards Blocks", max_stack: 32, atlas_pos: (11, 1), tools: Some(&[ToolType::Hand, ToolType::Axe]), combustibility: 1.5f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::Block, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Blocks, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::MuchOakBoardsBlocks, ItemDefinition { appropriate_block: Some(&[-1]), item_type: ItemType::MuchOakBoardsBlocks, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Much Oak Boards Blocks", max_stack: 8, atlas_pos: (12, 1), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::Stick, ItemDefinition { appropriate_block: None, item_type: ItemType::Stick, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Stick", max_stack: 64, atlas_pos: (8, 2), tools: None, combustibility: 0.5f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Materials, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::MuchSticks, ItemDefinition { appropriate_block: None, item_type: ItemType::MuchSticks, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Much Stick", max_stack: -1, atlas_pos: (9, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::StoneAxe, ItemDefinition { appropriate_block: None, item_type: ItemType::StoneAxe, class: ItemClass::Tool, tool_type: ToolType::Axe, tool_id: Tool::StoneAxe, durability: 700, name: "Stone Axe", max_stack: 1, atlas_pos: (10, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Tools, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::StonePickaxe, ItemDefinition { appropriate_block: None, item_type: ItemType::StonePickaxe, class: ItemClass::Tool, tool_type: ToolType::Pickaxe, tool_id: Tool::StonePickaxe, durability: 360, name: "Stone Pickaxe", max_stack: 1, atlas_pos: (10, 3), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Tools, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::StoneShovel, ItemDefinition { appropriate_block: None, item_type: ItemType::StoneShovel, class: ItemClass::Tool, tool_type: ToolType::Shovel, tool_id: Tool::StoneShovel, durability: 240, name: "Stone Shovel", max_stack: 1, atlas_pos: (10, 4), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Tools, right_click_action: ItemRmbAction::TillSoil, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::CactusNeedles, ItemDefinition { appropriate_block: None, item_type: ItemType::CactusNeedles, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Cactus Needles", max_stack: 16, atlas_pos: (15, 2), tools: None, combustibility: 0.25f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Materials, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::MuchCactusNeedles, ItemDefinition { appropriate_block: None, item_type: ItemType::MuchCactusNeedles, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Much Cactus Needles", max_stack: -1, atlas_pos: (16, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::CactusPulp, ItemDefinition { appropriate_block: None, item_type: ItemType::CactusPulp, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Cactus Pulp", max_stack: 8, atlas_pos: (17, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::Edible, satiety: 2, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Materials, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::MuchCactusPulp, ItemDefinition { appropriate_block: None, item_type: ItemType::MuchCactusPulp, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Much Cactus Needles", max_stack: -1, atlas_pos: (18, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::Campfire, ItemDefinition { appropriate_block: None, item_type: ItemType::Campfire, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Campfire", max_stack: 1, atlas_pos: (19, 2), tools: Some(&[ToolType::Hand]), combustibility: 1.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::Entity, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: Some("Campfire"), show_in_creative: true, cr_group: CreativeGroup::Workplaces, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::RabbitMeat, ItemDefinition { appropriate_block: None, item_type: ItemType::RabbitMeat, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Rabbit Meat", max_stack: 8, atlas_pos: (20, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::Edible, satiety: 2, cook_result: ItemType::RoastRabbitMeat as i32, refractory_level: 1, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Food, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::MuchRabbitMeat, ItemDefinition { appropriate_block: None, item_type: ItemType::MuchRabbitMeat, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Much Rabbit Meat", max_stack: -1, atlas_pos: (21, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::RoastRabbitMeat, ItemDefinition { appropriate_block: None, item_type: ItemType::RoastRabbitMeat, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Roasted Rabbit Meat", max_stack: 8, atlas_pos: (22, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::Edible, satiety: 10, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Food, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::MuchRoastRabbitMeat, ItemDefinition { appropriate_block: None, item_type: ItemType::MuchRoastRabbitMeat, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Much Roasted Rabbit Meat", max_stack: -1, atlas_pos: (23, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::Coal, ItemDefinition { appropriate_block: None, item_type: ItemType::Coal, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Coal", max_stack: 64, atlas_pos: (24, 2), tools: None, combustibility: 1.5f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Materials, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::MuchCoal, ItemDefinition { appropriate_block: None, item_type: ItemType::MuchCoal, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Much Coal", max_stack: -1, atlas_pos: (25, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::ClayBlock, ItemDefinition { appropriate_block: Some(&[crate::blocks::CLAY as i32]), item_type: ItemType::ClayBlock, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Clay Block", max_stack: 16, atlas_pos: (26, 1), tools: Some(&[ToolType::Hand, ToolType::Shovel]), combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::Block, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Blocks, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::ManyClayBlocks, ItemDefinition { appropriate_block: None, item_type: ItemType::ManyClayBlocks, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Much Clay Blocks", max_stack: -1, atlas_pos: (27, 1), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::Clay, ItemDefinition { appropriate_block: None, item_type: ItemType::Clay, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Clay", max_stack: 64, atlas_pos: (26, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: ItemType::Brick as i32, refractory_level: 1, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Materials, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::MuchClay, ItemDefinition { appropriate_block: None, item_type: ItemType::MuchClay, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Much Clay", max_stack: -1, atlas_pos: (27, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::BrickBlock, ItemDefinition { appropriate_block: Some(&[crate::blocks::BRICK_BLOCK as i32]), item_type: ItemType::BrickBlock, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Brick Block", max_stack: 32, atlas_pos: (28, 1), tools: Some(&[ToolType::Pickaxe]), combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::Block, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Blocks, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::ManyBrickBlocks, ItemDefinition { appropriate_block: None, item_type: ItemType::ManyBrickBlocks, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Many Brick Blocks", max_stack: -1, atlas_pos: (29, 1), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::Brick, ItemDefinition { appropriate_block: None, item_type: ItemType::Brick, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Brick", max_stack: 64, atlas_pos: (28, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Materials, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::ManyBricks, ItemDefinition { appropriate_block: None, item_type: ItemType::ManyBricks, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Many Bricks", max_stack: -1, atlas_pos: (29, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::BirchBoards, ItemDefinition { appropriate_block: Some(&[crate::blocks::BIRCH_BOARDS as i32]), item_type: ItemType::BirchBoards, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Birch Board", max_stack: 64, atlas_pos: (30, 2), tools: Some(&[ToolType::Hand, ToolType::Axe]), combustibility: 1.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Materials, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::MuchBirchBoards, ItemDefinition { appropriate_block: None, item_type: ItemType::MuchBirchBoards, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Much Birch Boards", max_stack: -1, atlas_pos: (31, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::BirchBoardsBlock, ItemDefinition { appropriate_block: Some(&[crate::blocks::BIRCH_BOARDS as i32]), item_type: ItemType::BirchBoardsBlock, class: ItemClass::Block, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Birch Boards Blocks", max_stack: 32, atlas_pos: (30, 1), tools: Some(&[ToolType::Hand, ToolType::Axe]), combustibility: 1.5f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::Block, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Blocks, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::MuchBirchBoardsBlocks, ItemDefinition { appropriate_block: Some(&[-1]), item_type: ItemType::MuchBirchBoardsBlocks, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Much Birch Boards Blocks", max_stack: 8, atlas_pos: (31, 1), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::TaigaGrassBlock, ItemDefinition { appropriate_block: Some(&[crate::blocks::TAIGA_GRASS as i32]), item_type: ItemType::TaigaGrassBlock, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Taiga Grass Block", max_stack: 32, atlas_pos: (32, 1), tools: Some(&[ToolType::Hand, ToolType::Shovel]), combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::Block, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Blocks, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::MuchTaigaGrassBlock, ItemDefinition { appropriate_block: None, item_type: ItemType::MuchTaigaGrassBlock, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Much Taiga Grass Block", max_stack: -1, atlas_pos: (33, 1), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::PineBoards, ItemDefinition { appropriate_block: Some(&[crate::blocks::PINE_BOARDS as i32]), item_type: ItemType::PineBoards, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Pine Board", max_stack: 64, atlas_pos: (34, 2), tools: Some(&[ToolType::Hand, ToolType::Axe]), combustibility: 1.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Materials, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::MuchPineBoards, ItemDefinition { appropriate_block: None, item_type: ItemType::MuchPineBoards, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Much Pine Boards", max_stack: -1, atlas_pos: (35, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::PineBoardsBlock, ItemDefinition { appropriate_block: Some(&[crate::blocks::PINE_BOARDS as i32]), item_type: ItemType::PineBoardsBlock, class: ItemClass::Block, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Pine Boards Blocks", max_stack: 32, atlas_pos: (34, 1), tools: Some(&[ToolType::Hand, ToolType::Axe]), combustibility: 1.5f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::Block, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Blocks, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::MuchPineBoardsBlocks, ItemDefinition { appropriate_block: Some(&[-1]), item_type: ItemType::MuchPineBoardsBlocks, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Much Pine Boards Blocks", max_stack: 8, atlas_pos: (35, 1), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::RawPotato, ItemDefinition { appropriate_block: Some(&[crate::blocks::TILLED_DIRT as i32]), item_type: ItemType::RawPotato, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Raw Potato", max_stack: 8, atlas_pos: (36, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::Edible, satiety: 1, cook_result: ItemType::BonfireFriedPotato as i32, refractory_level: 1, entity_id: Some("PotatoPlant"), show_in_creative: true, cr_group: CreativeGroup::Food, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::LotRawPotato, ItemDefinition { appropriate_block: None, item_type: ItemType::LotRawPotato, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Lot Raw Potato", max_stack: -1, atlas_pos: (37, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::BonfireFriedPotato, ItemDefinition { appropriate_block: None, item_type: ItemType::BonfireFriedPotato, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Bonfire-Fried Potato", max_stack: 8, atlas_pos: (38, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::Edible, satiety: 8, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Food, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::LotBonfireFriedPotatos, ItemDefinition { appropriate_block: None, item_type: ItemType::LotBonfireFriedPotatos, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Lot Bonfire-Fried Potatos", max_stack: -1, atlas_pos: (39, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::BoarMeat, ItemDefinition { appropriate_block: None, item_type: ItemType::BoarMeat, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Boar Meat", max_stack: 8, atlas_pos: (40, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::Edible, satiety: 3, cook_result: ItemType::RoastedBoarMeat as i32, refractory_level: 1, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Food, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::LotBoarMeat, ItemDefinition { appropriate_block: None, item_type: ItemType::LotBoarMeat, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Lot Boar Meat", max_stack: -1, atlas_pos: (41, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::RoastedBoarMeat, ItemDefinition { appropriate_block: None, item_type: ItemType::RoastedBoarMeat, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Roasted Boar Meat", max_stack: 8, atlas_pos: (42, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::Edible, satiety: 12, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Food, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::LotRoastedBoarMeat, ItemDefinition { appropriate_block: None, item_type: ItemType::LotRoastedBoarMeat, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Lot Boar Rabbit Meat", max_stack: -1, atlas_pos: (43, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::ClayOven, ItemDefinition { appropriate_block: None, item_type: ItemType::ClayOven, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Clay Oven", max_stack: 1, atlas_pos: (44, 2), tools: Some(&[ToolType::Pickaxe]), combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::Entity, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: Some("ClayOven"), show_in_creative: true, cr_group: CreativeGroup::Workplaces, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::FrozenDirtBlock, ItemDefinition { appropriate_block: Some(&[crate::blocks::FROZEN_DIRT as i32]), item_type: ItemType::FrozenDirtBlock, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Frozen Dirt Block", max_stack: 32, atlas_pos: (45, 1), tools: Some(&[ToolType::Hand, ToolType::Shovel]), combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::Block, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Blocks, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::FrozenDirtMuchBlocks, ItemDefinition { appropriate_block: None, item_type: ItemType::FrozenDirtMuchBlocks, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Frozen Dirt Much Block", max_stack: -1, atlas_pos: (46, 1), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::FrozenStoneBlock, ItemDefinition { appropriate_block: Some(&[crate::blocks::FROZEN_STONE as i32]), item_type: ItemType::FrozenStoneBlock, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Frozen Stone Block", max_stack: 32, atlas_pos: (47, 1), tools: Some(&[ToolType::Pickaxe]), combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::Block, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Blocks, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::FrozenStoneMuchBlocks, ItemDefinition { appropriate_block: None, item_type: ItemType::FrozenStoneMuchBlocks, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Frozen Stone Much Block", max_stack: -1, atlas_pos: (48, 1), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::FrozenGrassBlock, ItemDefinition { appropriate_block: Some(&[crate::blocks::FROZEN_GRASS as i32]), item_type: ItemType::FrozenGrassBlock, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Frozen Grass Block", max_stack: 32, atlas_pos: (49, 1), tools: Some(&[ToolType::Hand, ToolType::Shovel]), combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::Block, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Blocks, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::FrozenGrassMuchBlocks, ItemDefinition { appropriate_block: None, item_type: ItemType::FrozenGrassMuchBlocks, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Frozen Grass Much Block", max_stack: -1, atlas_pos: (50, 1), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::BubbleIceBlock, ItemDefinition { appropriate_block: Some(&[crate::blocks::BUBBLE_ICE as i32]), item_type: ItemType::BubbleIceBlock, class: ItemClass::Block, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Bubble Ice Block", max_stack: 32, atlas_pos: (51, 1), tools: Some(&[ToolType::Hand, ToolType::Pickaxe, ToolType::Shovel, ToolType::Axe]), combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::Block, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Blocks, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::BubbleIceMuchBlocks, ItemDefinition { appropriate_block: Some(&[-1]), item_type: ItemType::BubbleIceMuchBlocks, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Much Bubble Ice Blocks", max_stack: 8, atlas_pos: (52, 1), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::SequoiaBoards, ItemDefinition { appropriate_block: Some(&[crate::blocks::SEQUOIA_BOARDS as i32]), item_type: ItemType::SequoiaBoards, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Sequoia Boards", max_stack: 64, atlas_pos: (53, 2), tools: Some(&[ToolType::Hand, ToolType::Axe]), combustibility: 1.5f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Materials, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::MuchSequoiaBoards, ItemDefinition { appropriate_block: None, item_type: ItemType::MuchSequoiaBoards, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Much Sequoia Boards", max_stack: -1, atlas_pos: (54, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::SequoiaBoardsBlock, ItemDefinition { appropriate_block: Some(&[crate::blocks::SEQUOIA_BOARDS as i32]), item_type: ItemType::SequoiaBoardsBlock, class: ItemClass::Block, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Sequoia Boards Block", max_stack: 32, atlas_pos: (53, 1), tools: Some(&[ToolType::Hand, ToolType::Axe]), combustibility: 2.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::Block, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Blocks, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::MuchSequoiaBoardsBlocks, ItemDefinition { appropriate_block: Some(&[-1]), item_type: ItemType::MuchSequoiaBoardsBlocks, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Much Sequoia Boards Blocks", max_stack: 8, atlas_pos: (54, 1), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::RowanBoards, ItemDefinition { appropriate_block: Some(&[crate::blocks::ROWAN_BOARDS as i32]), item_type: ItemType::RowanBoards, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Rowan Boards", max_stack: 64, atlas_pos: (55, 2), tools: Some(&[ToolType::Hand, ToolType::Axe]), combustibility: 1.2f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Materials, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::MuchRowanBoards, ItemDefinition { appropriate_block: None, item_type: ItemType::MuchRowanBoards, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Much Rowan Boards", max_stack: -1, atlas_pos: (56, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::RowanBoardsBlock, ItemDefinition { appropriate_block: Some(&[crate::blocks::ROWAN_BOARDS as i32]), item_type: ItemType::RowanBoardsBlock, class: ItemClass::Block, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Rowan Boards Block", max_stack: 32, atlas_pos: (55, 1), tools: Some(&[ToolType::Hand, ToolType::Axe]), combustibility: 1.8f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::Block, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Blocks, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::MuchRowanBoardsBlocks, ItemDefinition { appropriate_block: Some(&[-1]), item_type: ItemType::MuchRowanBoardsBlocks, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Much Rowan Boards Blocks", max_stack: 8, atlas_pos: (56, 1), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::RowanBerries, ItemDefinition { appropriate_block: None, item_type: ItemType::RowanBerries, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Rowan Berries", max_stack: 16, atlas_pos: (57, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::Edible, satiety: 1, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Food, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::MuchRowanBerries, ItemDefinition { appropriate_block: None, item_type: ItemType::MuchRowanBerries, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Much Rowan Berries", max_stack: -1, atlas_pos: (58, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::SeaBuchthornBoards, ItemDefinition { appropriate_block: Some(&[crate::blocks::SEA_BUCHTHORN_BOARDS as i32]), item_type: ItemType::RowanBoards, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Sea-Buchthorn Boards", max_stack: 64, atlas_pos: (59, 2), tools: Some(&[ToolType::Hand, ToolType::Axe]), combustibility: 1.3f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Materials, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::MuchSeaBuchthornBoards, ItemDefinition { appropriate_block: None, item_type: ItemType::MuchSeaBuchthornBoards, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Much Sea-Buchthorn Boards", max_stack: -1, atlas_pos: (60, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::SeaBuchthornBoardsBlock, ItemDefinition { appropriate_block: Some(&[crate::blocks::SEA_BUCHTHORN_BOARDS as i32]), item_type: ItemType::SeaBuchthornBoardsBlock, class: ItemClass::Block, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Sea Buch-thorn Boards Block", max_stack: 32, atlas_pos: (59, 1), tools: Some(&[ToolType::Hand, ToolType::Axe]), combustibility: 1.9f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::Block, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Blocks, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::MuchSeaBuchthornBoardsBlocks, ItemDefinition { appropriate_block: Some(&[-1]), item_type: ItemType::MuchSeaBuchthornBoardsBlocks, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Much Sea-Buchthorn Boards Blocks", max_stack: 8, atlas_pos: (60, 1), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::SeaBuchthornBerries, ItemDefinition { appropriate_block: None, item_type: ItemType::SeaBuchthornBerries, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Sea-Buchthorn Berries", max_stack: 16, atlas_pos: (61, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::Edible, satiety: 1, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Food, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::MuchSeaBuchthornBerries, ItemDefinition { appropriate_block: None, item_type: ItemType::MuchSeaBuchthornBerries, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "MuchSeaBuchthornBerries", max_stack: -1, atlas_pos: (62, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::OakSprout, ItemDefinition { appropriate_block: Some(&[crate::blocks::GRASS as i32, crate::blocks::TAIGA_GRASS as i32, crate::blocks::FOREST_FLOOR as i32, crate::blocks::DIRT as i32, crate::blocks::TILLED_DIRT as i32]), item_type: ItemType::OakSprout, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Oak Sprout", max_stack: 16, atlas_pos: (63, 2), tools: None, combustibility: 0.2f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::Entity, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: Some("OakSprout"), show_in_creative: true, cr_group: CreativeGroup::Flora, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::LotOakSprout, ItemDefinition { appropriate_block: None, item_type: ItemType::LotOakSprout, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Lot Oak Sprout", max_stack: -1, atlas_pos: (64, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::BirchSprout, ItemDefinition { appropriate_block: Some(&[crate::blocks::GRASS as i32, crate::blocks::TAIGA_GRASS as i32, crate::blocks::FOREST_FLOOR as i32, crate::blocks::DIRT as i32, crate::blocks::TILLED_DIRT as i32]), item_type: ItemType::BirchSprout, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Birch Sprout", max_stack: 16, atlas_pos: (63, 3), tools: None, combustibility: 0.2f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::Entity, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: Some("BirchSprout"), show_in_creative: true, cr_group: CreativeGroup::Flora, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::LotBirchSprout, ItemDefinition { appropriate_block: None, item_type: ItemType::LotBirchSprout, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Lot Birch Sprout", max_stack: -1, atlas_pos: (64, 3), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::PineSprout, ItemDefinition { appropriate_block: Some(&[crate::blocks::GRASS as i32, crate::blocks::TAIGA_GRASS as i32, crate::blocks::FOREST_FLOOR as i32, crate::blocks::DIRT as i32, crate::blocks::TILLED_DIRT as i32]), item_type: ItemType::PineSprout, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Pine Sprout", max_stack: 16, atlas_pos: (63, 4), tools: None, combustibility: 0.2f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::Entity, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: Some("PineSprout"), show_in_creative: true, cr_group: CreativeGroup::Flora, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::LotPineSprout, ItemDefinition { appropriate_block: None, item_type: ItemType::LotPineSprout, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Lot Pine Sprout", max_stack: -1, atlas_pos: (64, 4), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::SequoiaSprout, ItemDefinition { appropriate_block: Some(&[crate::blocks::FROZEN_GRASS as i32, crate::blocks::FROZEN_DIRT as i32]), item_type: ItemType::SequoiaSprout, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Sequoia Sprout", max_stack: 16, atlas_pos: (63, 5), tools: None, combustibility: 0.3f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::Entity, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: Some("SequoiaSprout"), show_in_creative: true, cr_group: CreativeGroup::Flora, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::LotSequoiaSprout, ItemDefinition { appropriate_block: None, item_type: ItemType::LotSequoiaSprout, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Lot Sequoia Sprout", max_stack: -1, atlas_pos: (64, 5), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::RowanSprout, ItemDefinition { appropriate_block: Some(&[crate::blocks::FROZEN_GRASS as i32, crate::blocks::FROZEN_DIRT as i32]), item_type: ItemType::RowanSprout, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Rowan Sprout", max_stack: 16, atlas_pos: (63, 6), tools: None, combustibility: 0.25f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::Entity, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: Some("RowanSprout"), show_in_creative: true, cr_group: CreativeGroup::Flora, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::LotRowanSprout, ItemDefinition { appropriate_block: None, item_type: ItemType::LotRowanSprout, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Lot Rowan Sprout", max_stack: -1, atlas_pos: (64, 6), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::SeaBuchthornSprout, ItemDefinition { appropriate_block: Some(&[crate::blocks::FROZEN_GRASS as i32, crate::blocks::FROZEN_DIRT as i32]), item_type: ItemType::SeaBuchthornSprout, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Sea-Buchthorn Sprout", max_stack: 16, atlas_pos: (63, 7), tools: None, combustibility: 0.28f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::Entity, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: Some("SeaBuchthornSprout"), show_in_creative: true, cr_group: CreativeGroup::Flora, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::LotSeaBuchthornSprout, ItemDefinition { appropriate_block: None, item_type: ItemType::LotSeaBuchthornSprout, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Lot Sea-Buchthorn Sprout", max_stack: -1, atlas_pos: (64, 7), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::Flint, ItemDefinition { appropriate_block: None, item_type: ItemType::Flint, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Flint", max_stack: 32, atlas_pos: (65, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Materials, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::LotFlint, ItemDefinition { appropriate_block: None, item_type: ItemType::LotFlint, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Lot Flint", max_stack: -1, atlas_pos: (66, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::Rope, ItemDefinition { appropriate_block: None, item_type: ItemType::Rope, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Rope", max_stack: 16, atlas_pos: (67, 2), tools: None, combustibility: 0.6f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Materials, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::MuchRope, ItemDefinition { appropriate_block: None, item_type: ItemType::MuchRope, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Much Rope", max_stack: -1, atlas_pos: (68, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::AmberOre, ItemDefinition { appropriate_block: None, item_type: ItemType::AmberOre, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Amber", max_stack: 32, atlas_pos: (69, 2), tools: None, combustibility: 4.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Materials, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::LotAmberOre, ItemDefinition { appropriate_block: None, item_type: ItemType::LotAmberOre, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Lot Amber", max_stack: -1, atlas_pos: (70, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::Torch, ItemDefinition { appropriate_block: None, item_type: ItemType::Torch, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Torch", max_stack: 8, atlas_pos: (71, 2), tools: None, combustibility: 0.1f32, light_intensity: 30.0f32, light_range: 12.0f32, warming: true, place: PlaceMode::Entity, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: Some("Torch"), show_in_creative: true, cr_group: CreativeGroup::Tools, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::IronOre, ItemDefinition { appropriate_block: None, item_type: ItemType::IronOre, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Iron Ore", max_stack: 16, atlas_pos: (72, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: ItemType::IronIngor as i32, refractory_level: 2, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Materials, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::LotIronOres, ItemDefinition { appropriate_block: None, item_type: ItemType::LotIronOres, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Lot Iron Ores", max_stack: -1, atlas_pos: (73, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::IronIngor, ItemDefinition { appropriate_block: None, item_type: ItemType::IronIngor, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Iron Ingor", max_stack: 16, atlas_pos: (74, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Materials, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::LotIronIngors, ItemDefinition { appropriate_block: None, item_type: ItemType::LotIronIngors, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Lot Iron Ingors", max_stack: -1, atlas_pos: (75, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::IronAxe, ItemDefinition { appropriate_block: None, item_type: ItemType::IronAxe, class: ItemClass::Tool, tool_type: ToolType::Axe, tool_id: Tool::IronAxe, durability: 1400, name: "Iron Axe", max_stack: 1, atlas_pos: (10, 6), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Tools, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::IronPickaxe, ItemDefinition { appropriate_block: None, item_type: ItemType::IronPickaxe, class: ItemClass::Tool, tool_type: ToolType::Pickaxe, tool_id: Tool::IronPickaxe, durability: 720, name: "Iron Pickaxe", max_stack: 1, atlas_pos: (10, 7), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Tools, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::IronShovel, ItemDefinition { appropriate_block: None, item_type: ItemType::IronShovel, class: ItemClass::Tool, tool_type: ToolType::Shovel, tool_id: Tool::IronShovel, durability: 480, name: "Iron Shovel", max_stack: 1, atlas_pos: (10, 8), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Tools, right_click_action: ItemRmbAction::TillSoil, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::MeadowMushroom, ItemDefinition { appropriate_block: None, item_type: ItemType::MeadowMushroom, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Meadow Mushroom", max_stack: 16, atlas_pos: (76, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::Edible, satiety: 1, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Food, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::LotMeadowMushrooms, ItemDefinition { appropriate_block: None, item_type: ItemType::LotMeadowMushrooms, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Lot Meadow Mushrooms", max_stack: -1, atlas_pos: (77, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::ForestCapMushroom, ItemDefinition { appropriate_block: None, item_type: ItemType::ForestCapMushroom, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "ForestCap Mushroom", max_stack: 16, atlas_pos: (76, 3), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::Edible, satiety: 1, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Food, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::LotForestCapMushrooms, ItemDefinition { appropriate_block: None, item_type: ItemType::LotForestCapMushrooms, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Lot Forest Cap Mushrooms", max_stack: -1, atlas_pos: (77, 3), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::BogMushroom, ItemDefinition { appropriate_block: None, item_type: ItemType::BogMushroom, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Bog Mushroom", max_stack: 16, atlas_pos: (76, 4), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::Edible, satiety: 1, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Food, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::LotBogMushrooms, ItemDefinition { appropriate_block: None, item_type: ItemType::LotBogMushrooms, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Lot Bog Mushrooms", max_stack: -1, atlas_pos: (77, 4), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::FrostMushroom, ItemDefinition { appropriate_block: None, item_type: ItemType::FrostMushroom, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Frost Mushroom", max_stack: 16, atlas_pos: (76, 5), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::Edible, satiety: 1, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Food, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::LotFrostMushrooms, ItemDefinition { appropriate_block: None, item_type: ItemType::LotFrostMushrooms, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Lot Frost Mushrooms", max_stack: -1, atlas_pos: (77, 5), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::Bone, ItemDefinition { appropriate_block: None, item_type: ItemType::Bone, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Bone", max_stack: 8, atlas_pos: (78, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Materials, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::LotBones, ItemDefinition { appropriate_block: None, item_type: ItemType::LotBones, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Lot Bones", max_stack: -1, atlas_pos: (79, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::BoneMeal, ItemDefinition { appropriate_block: None, item_type: ItemType::BoneMeal, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Bone Meal", max_stack: 32, atlas_pos: (80, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Materials, right_click_action: ItemRmbAction::None, fertilize_seconds: 20.0f32, extra_slots: 0 }),
    (ItemType::LotBonesMeal, ItemDefinition { appropriate_block: None, item_type: ItemType::LotBonesMeal, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Lot Bones Meal", max_stack: -1, atlas_pos: (81, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::BoneNeedle, ItemDefinition { appropriate_block: None, item_type: ItemType::BoneNeedle, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Bone Needle", max_stack: 32, atlas_pos: (82, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Materials, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::LotBoneNeedles, ItemDefinition { appropriate_block: None, item_type: ItemType::LotBoneNeedles, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Lot Bone Needles", max_stack: -1, atlas_pos: (83, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::Bag, ItemDefinition { appropriate_block: None, item_type: ItemType::Bag, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Bag", max_stack: 1, atlas_pos: (84, 2), tools: None, combustibility: 0.5f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Tools, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 4 }),
    (ItemType::LotBags, ItemDefinition { appropriate_block: None, item_type: ItemType::LotBags, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Lot Bags", max_stack: -1, atlas_pos: (85, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::Pelt, ItemDefinition { appropriate_block: None, item_type: ItemType::Pelt, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Pelt", max_stack: 8, atlas_pos: (86, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Materials, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::MuchPelts, ItemDefinition { appropriate_block: None, item_type: ItemType::MuchPelts, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Much Pelts", max_stack: -1, atlas_pos: (87, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::Quartz, ItemDefinition { appropriate_block: None, item_type: ItemType::Quartz, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Quartz", max_stack: 8, atlas_pos: (88, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Materials, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::MuchQuartz, ItemDefinition { appropriate_block: None, item_type: ItemType::MuchQuartz, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Much Quartz", max_stack: -1, atlas_pos: (89, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::QuartzBricksBlock, ItemDefinition { appropriate_block: Some(&[crate::blocks::QUARTZ_BRICKS as i32]), item_type: ItemType::QuartzBricksBlock, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Quartz Bricks Block", max_stack: 32, atlas_pos: (88, 1), tools: Some(&[ToolType::Pickaxe]), combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::Block, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Blocks, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::MuchQuartzBricksBlocks, ItemDefinition { appropriate_block: None, item_type: ItemType::MuchQuartzBricksBlocks, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Much Quartz Bricks Blocks", max_stack: -1, atlas_pos: (89, 1), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::StrawPart, ItemDefinition { appropriate_block: None, item_type: ItemType::StrawPart, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Straw", max_stack: 64, atlas_pos: (4, 3), tools: None, combustibility: 0.2f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Materials, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::StrawMuchParts, ItemDefinition { appropriate_block: None, item_type: ItemType::StrawMuchParts, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Straw Much Part", max_stack: -1, atlas_pos: (5, 3), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::WormMeat, ItemDefinition { appropriate_block: None, item_type: ItemType::WormMeat, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Worm Meat", max_stack: 8, atlas_pos: (90, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::Edible, satiety: 2, cook_result: ItemType::RoastedWormMeat as i32, refractory_level: 1, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Food, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::MuchWormMeat, ItemDefinition { appropriate_block: None, item_type: ItemType::MuchWormMeat, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Much Worm Meat", max_stack: -1, atlas_pos: (91, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::RoastedWormMeat, ItemDefinition { appropriate_block: None, item_type: ItemType::RoastedWormMeat, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Roasted Worm Meat", max_stack: 8, atlas_pos: (92, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::Edible, satiety: 14, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Food, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::MuchRoastedWormMeat, ItemDefinition { appropriate_block: None, item_type: ItemType::MuchRoastedWormMeat, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Much Roasted Worm Meat", max_stack: -1, atlas_pos: (93, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::SpiderWeb, ItemDefinition { appropriate_block: None, item_type: ItemType::SpiderWeb, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Spider Web", max_stack: 64, atlas_pos: (94, 2), tools: None, combustibility: 0.03f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Materials, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::MuchSpiderWeb, ItemDefinition { appropriate_block: None, item_type: ItemType::MuchSpiderWeb, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Much Spider Web", max_stack: -1, atlas_pos: (95, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::WolfMeat, ItemDefinition { appropriate_block: None, item_type: ItemType::WolfMeat, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Wolf Meat", max_stack: 8, atlas_pos: (96, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::Edible, satiety: 3, cook_result: ItemType::RoastedWolfMeat as i32, refractory_level: 1, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Food, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::MuchWolfMeat, ItemDefinition { appropriate_block: None, item_type: ItemType::MuchWolfMeat, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Much Wolf Meat", max_stack: -1, atlas_pos: (97, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::RoastedWolfMeat, ItemDefinition { appropriate_block: None, item_type: ItemType::RoastedWolfMeat, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Roasted Wolf Meat", max_stack: 8, atlas_pos: (98, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::Edible, satiety: 12, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: true, cr_group: CreativeGroup::Food, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::MuchRoastedWolfMeat, ItemDefinition { appropriate_block: None, item_type: ItemType::MuchRoastedWolfMeat, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Much Roasted Wolf Meat", max_stack: -1, atlas_pos: (99, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::AssembledArmor, ItemDefinition { appropriate_block: None, item_type: ItemType::AssembledArmor, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Assembled Armor", max_stack: 1, atlas_pos: (100, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::LotAssembledArmor, ItemDefinition { appropriate_block: None, item_type: ItemType::LotAssembledArmor, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Lot Assembled Armor", max_stack: -1, atlas_pos: (101, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::ArmorTable, ItemDefinition { appropriate_block: None, item_type: ItemType::ArmorTable, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Armor Table", max_stack: 1, atlas_pos: (102, 2), tools: Some(&[ToolType::Pickaxe]), combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::Entity, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: Some("ArmorTable"), show_in_creative: true, cr_group: CreativeGroup::Workplaces, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
    (ItemType::LotArmorTable, ItemDefinition { appropriate_block: None, item_type: ItemType::LotArmorTable, class: ItemClass::Item, tool_type: ToolType::Hand, tool_id: Tool::Hand, durability: -1, name: "Lot Armor Table", max_stack: -1, atlas_pos: (103, 2), tools: None, combustibility: 0.0f32, light_intensity: 0.0f32, light_range: 0.0f32, warming: false, place: PlaceMode::None, satiety: 0, cook_result: 0, refractory_level: 0, entity_id: None, show_in_creative: false, cr_group: CreativeGroup::None, right_click_action: ItemRmbAction::None, fertilize_seconds: 0.0f32, extra_slots: 0 }),
];
/// Index into `DEFINITIONS` for a dictionary key id.
pub fn definition_index(id: i32) -> Option<usize> {
    match id {
        0 => Some(0),
        10 => Some(1),
        20 => Some(2),
        30 => Some(3),
        40 => Some(4),
        70 => Some(5),
        41 => Some(6),
        51 => Some(7),
        42 => Some(8),
        52 => Some(9),
        1 => Some(10),
        11 => Some(11),
        2 => Some(12),
        12 => Some(13),
        21 => Some(14),
        31 => Some(15),
        22 => Some(16),
        32 => Some(17),
        131 => Some(18),
        141 => Some(19),
        132 => Some(20),
        142 => Some(21),
        61 => Some(22),
        71 => Some(23),
        112 => Some(24),
        122 => Some(25),
        111 => Some(26),
        121 => Some(27),
        82 => Some(28),
        92 => Some(29),
        102 => Some(30),
        103 => Some(31),
        104 => Some(32),
        152 => Some(33),
        162 => Some(34),
        172 => Some(35),
        182 => Some(36),
        192 => Some(37),
        202 => Some(38),
        212 => Some(39),
        222 => Some(40),
        232 => Some(41),
        242 => Some(42),
        252 => Some(43),
        261 => Some(44),
        271 => Some(45),
        262 => Some(46),
        272 => Some(47),
        282 => Some(48),
        292 => Some(49),
        281 => Some(50),
        291 => Some(51),
        302 => Some(52),
        312 => Some(53),
        301 => Some(54),
        311 => Some(55),
        321 => Some(56),
        331 => Some(57),
        342 => Some(58),
        352 => Some(59),
        341 => Some(60),
        351 => Some(61),
        362 => Some(62),
        372 => Some(63),
        382 => Some(64),
        392 => Some(65),
        402 => Some(66),
        412 => Some(67),
        422 => Some(68),
        432 => Some(69),
        442 => Some(70),
        451 => Some(71),
        461 => Some(72),
        471 => Some(73),
        481 => Some(74),
        491 => Some(75),
        501 => Some(76),
        511 => Some(77),
        521 => Some(78),
        532 => Some(79),
        542 => Some(80),
        531 => Some(81),
        541 => Some(82),
        552 => Some(83),
        562 => Some(84),
        551 => Some(85),
        561 => Some(86),
        572 => Some(87),
        582 => Some(88),
        592 => Some(89),
        602 => Some(90),
        591 => Some(91),
        601 => Some(92),
        612 => Some(93),
        622 => Some(94),
        632 => Some(95),
        642 => Some(96),
        633 => Some(97),
        643 => Some(98),
        634 => Some(99),
        644 => Some(100),
        635 => Some(101),
        645 => Some(102),
        636 => Some(103),
        646 => Some(104),
        637 => Some(105),
        647 => Some(106),
        652 => Some(107),
        662 => Some(108),
        672 => Some(109),
        687 => Some(110),
        692 => Some(111),
        707 => Some(112),
        717 => Some(113),
        722 => Some(114),
        732 => Some(115),
        742 => Some(116),
        752 => Some(117),
        106 => Some(118),
        107 => Some(119),
        108 => Some(120),
        762 => Some(121),
        772 => Some(122),
        763 => Some(123),
        773 => Some(124),
        764 => Some(125),
        774 => Some(126),
        765 => Some(127),
        775 => Some(128),
        782 => Some(129),
        792 => Some(130),
        802 => Some(131),
        812 => Some(132),
        822 => Some(133),
        832 => Some(134),
        842 => Some(135),
        852 => Some(136),
        862 => Some(137),
        872 => Some(138),
        882 => Some(139),
        892 => Some(140),
        881 => Some(141),
        891 => Some(142),
        43 => Some(143),
        53 => Some(144),
        902 => Some(145),
        912 => Some(146),
        922 => Some(147),
        932 => Some(148),
        942 => Some(149),
        952 => Some(150),
        962 => Some(151),
        972 => Some(152),
        982 => Some(153),
        992 => Some(154),
        1002 => Some(155),
        1012 => Some(156),
        1022 => Some(157),
        1032 => Some(158),
        _ => None,
    }
}
// @@GENERATED-END

// ------------------------------------------------------------------ lookups (ItemsDataBase.*)

/// Iterate `definitions.Values` in C# order.
pub fn all_definitions() -> impl Iterator<Item = &'static ItemDefinition> {
    DEFINITIONS.iter().map(|(_, d)| d)
}

/// `ItemsDataBase.Get(ItemType)` (dictionary lookup; None where C# would throw KeyNotFound).
pub fn try_get(t: ItemType) -> Option<&'static ItemDefinition> {
    definition_index(t as i32).map(|i| &DEFINITIONS[i].1)
}

/// `ItemsDataBase.Get(ItemType)`; panics like the C# `KeyNotFoundException` if the type has no definition.
pub fn get(t: ItemType) -> &'static ItemDefinition {
    try_get(t).expect("ItemsDataBase.Get: no definition for item type")
}

/// `ItemsDataBase.Get(BlockType, ToolType)` (FirstOrDefault): first definition appropriate for `block`
/// that lists `tool`; None where C# would return `default`.
pub fn get_by_block_tool(block: i32, tool: ToolType) -> Option<&'static ItemDefinition> {
    all_definitions().find(|d| d.appropriate_for_block(block) && d.has_tool(tool))
}

/// `ItemsDataBase.Get(string Name)`: first definition whose Name equals `name`.
pub fn get_by_name(name: &str) -> Option<&'static ItemDefinition> {
    all_definitions().find(|d| d.name == name)
}

/// `ItemsDataBase.TryGet(BlockType, ToolType, out def)`.
pub fn try_get_block_tool(block: i32, tool: ToolType) -> Option<&'static ItemDefinition> {
    get_by_block_tool(block, tool).filter(|d| !d.name.is_empty())
}

/// `ItemsDataBase.IsToolAllowedFor`.
pub fn is_tool_allowed_for(block: i32, tool: ToolType) -> bool {
    let has_any_requirement = all_definitions().any(|d| {
        d.appropriate_for_block(block) && matches!(d.tools, Some(t) if !t.is_empty())
    });
    if !has_any_requirement {
        return true;
    }
    all_definitions().any(|d| d.appropriate_for_block(block) && d.has_tool(tool))
}

/// `ItemsDataBase.TryGetItemForBlock`.
pub fn try_get_item_for_block(block: i32) -> Option<&'static ItemDefinition> {
    for d in all_definitions() {
        if d.place == PlaceMode::Block && d.appropriate_for_block(block) {
            return Some(d);
        }
    }
    for d in all_definitions() {
        let no_blocks = match d.appropriate_block {
            None => true,
            Some(l) => l.is_empty(),
        };
        if d.place == PlaceMode::Block && no_blocks {
            return Some(d);
        }
    }
    None
}

/// `ItemsDataBase.TryGetAnyForBlock`.
pub fn try_get_any_for_block(block: i32) -> Option<&'static ItemDefinition> {
    all_definitions().find(|d| d.appropriate_for_block(block)).filter(|d| !d.name.is_empty())
}

/// `ItemsDataBase.TryGetByIndex`.
pub fn try_get_by_index(index: i32) -> Option<&'static ItemDefinition> {
    if index <= 0 {
        return None;
    }
    let d = definition_index(index).map(|i| &DEFINITIONS[i].1)?;
    if d.name.is_empty() {
        None
    } else {
        Some(d)
    }
}

/// `ItemsDataBase.GetByIndex` (panics where C# throws).
pub fn get_by_index(index: i32) -> &'static ItemDefinition {
    let i = definition_index(index).expect("ItemsDataBase.GetByIndex: unknown index");
    &DEFINITIONS[i].1
}

/// `ItemsDataBase.IsToolIndex`.
pub fn is_tool_index(index: i32) -> bool {
    if index <= 0 {
        return false;
    }
    match try_get_by_index(index) {
        Some(d) => d.class == ItemClass::Tool && d.tool_type != ToolType::Hand,
        None => false,
    }
}

/// `ItemsDataBase.ResolveArmorVisualItemIndex`.
pub fn resolve_armor_visual_item_index(fallback_index: i32, has_armor_data: bool) -> i32 {
    if !has_armor_data {
        return fallback_index;
    }
    let armor_index = ItemType::AssembledArmor as i32;
    if try_get_by_index(armor_index).is_some() {
        armor_index
    } else {
        fallback_index
    }
}

// ------------------------------------------------------------------ ItemStackRules

pub const BLOCKS_MAX_STACK: i32 = 128;
pub const MATERIALS_MAX_STACK: i32 = 64;
pub const FOOD_MAX_STACK: i32 = 32;
pub const FLORA_MAX_STACK: i32 = 64;
pub const WORKPLACES_MAX_STACK: i32 = 1;
pub const TOOLS_GROUP_MAX_STACK: i32 = 32;
pub const MISC_MAX_STACK: i32 = 32;

const RARE_MATERIAL_STACK16: [ItemType; 4] = [ItemType::AmberOre, ItemType::IronOre, ItemType::IronIngor, ItemType::Quartz];

const FORCE_STACK16: [ItemType; 13] = [
    ItemType::OakSprout,
    ItemType::BirchSprout,
    ItemType::PineSprout,
    ItemType::SequoiaSprout,
    ItemType::RowanSprout,
    ItemType::SeaBuchthornSprout,
    ItemType::LotOakSprout,
    ItemType::LotBirchSprout,
    ItemType::LotPineSprout,
    ItemType::LotSequoiaSprout,
    ItemType::LotRowanSprout,
    ItemType::LotSeaBuchthornSprout,
    ItemType::Torch,
];

const FORCE_STACK1: [ItemType; 6] = [
    ItemType::BlocksGroup,
    ItemType::ToolsGroup,
    ItemType::WorkplacesGroup,
    ItemType::FoodGroup,
    ItemType::MaterialsGroup,
    ItemType::FloraGroup,
];

fn resolve_creative_group_limit(g: CreativeGroup) -> i32 {
    match g {
        CreativeGroup::Blocks => BLOCKS_MAX_STACK,
        CreativeGroup::Materials => MATERIALS_MAX_STACK,
        CreativeGroup::Food => FOOD_MAX_STACK,
        CreativeGroup::Flora => FLORA_MAX_STACK,
        CreativeGroup::Workplaces => WORKPLACES_MAX_STACK,
        CreativeGroup::Tools => TOOLS_GROUP_MAX_STACK,
        CreativeGroup::Misc => MISC_MAX_STACK,
        _ => 0,
    }
}

fn try_resolve_item_override(t: ItemType) -> Option<i32> {
    if FORCE_STACK1.contains(&t) {
        return Some(1);
    }
    if RARE_MATERIAL_STACK16.contains(&t) || FORCE_STACK16.contains(&t) {
        return Some(16);
    }
    None
}

/// `ItemStackRules.Resolve`.
pub fn item_stack_resolve(def: &ItemDefinition) -> i32 {
    if def.class == ItemClass::Tool || def.extra_slots > 0 {
        return 1;
    }
    if let Some(v) = try_resolve_item_override(def.item_type) {
        return v;
    }
    let by_group = resolve_creative_group_limit(def.cr_group);
    if by_group > 0 {
        return by_group;
    }
    def.max_stack.max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_match_csharp() {
        assert_eq!(ITEM_TYPE_COUNT, ItemType::ALL.len());
        assert_eq!(DEFINITION_COUNT, DEFINITIONS.len());
        // sanity: every enum id round-trips
        for t in ItemType::ALL {
            assert_eq!(ItemType::from_i32(t as i32), Some(t));
        }
        // if the Unity source is available, compare counts against it
        let p = r"S:\UNITY\Projects\_OldProjects\IsLands-Multiplayer\Assets\Project\Code\Gameplay\Items\ItemsDataBase.cs";
        if let Ok(s) = std::fs::read_to_string(p) {
            let a = s.find("public static readonly Dictionary<ItemType, ItemDefinition> definitions").unwrap();
            let b = s.find("public static ItemDefinition Get(ItemType type)").unwrap();
            let n_defs = s[a..b].matches("new ItemDefinition(").count();
            assert_eq!(n_defs, DEFINITIONS.len());
            let e0 = s.find("public enum ItemType : int").unwrap();
            let e1 = s[e0..].find("public enum ItemClass").unwrap();
            let n_enum = s[e0..e0 + e1].lines().filter(|l| {
                let l = l.trim();
                !l.starts_with("//") && l.contains(" = ") && l.ends_with(',')
            }).count();
            assert_eq!(n_enum, ITEM_TYPE_COUNT);
        }
    }

    #[test]
    fn ids_identical() {
        assert_eq!(ItemType::BlocksGroup as i32, 0);
        assert_eq!(ItemType::DirtBlock as i32, 1);
        assert_eq!(ItemType::DirtPart as i32, 2);
        assert_eq!(ItemType::GrassBlock as i32, 41);
        assert_eq!(ItemType::StoneAxe as i32, 102);
        assert_eq!(ItemType::Brick as i32, 281);
        assert_eq!(ItemType::BrickBlock as i32, 282);
        assert_eq!(ItemType::Torch as i32, 717);
        assert_eq!(ItemType::IronShovel as i32, 108);
        assert_eq!(ItemType::AssembledArmor as i32, 1002);
        assert_eq!(ItemType::LotArmorTable as i32, 1032);
        assert_eq!(ItemType::SandBlock as i32, 131);
        assert_eq!(ItemType::MuchRope as i32, 687);
        assert_eq!(ItemType::LotAmberOre as i32, 707);
    }

    #[test]
    fn sample_definitions() {
        let d = get(ItemType::GrassBlock);
        assert_eq!(d.name, "Grass Block");
        assert_eq!(d.max_stack, 32);
        assert_eq!(d.atlas_pos, (4, 1));
        assert_eq!(d.place, PlaceMode::Block);
        assert_eq!(d.appropriate_block, Some(&[crate::blocks::GRASS as i32][..]));
        assert_eq!(d.tools, Some(&[ToolType::Hand, ToolType::Shovel][..]));
        assert_eq!(d.cr_group, CreativeGroup::Blocks);

        let d = get(ItemType::StoneAxe);
        assert_eq!(d.class, ItemClass::Tool);
        assert_eq!(d.tool_type, ToolType::Axe);
        assert_eq!(d.durability, 700);
        assert_eq!(d.tool_id, Tool::StoneAxe);
        assert_eq!(d.max_stack, 1);

        assert_eq!(get(ItemType::IronPickaxe).durability, 720);
        assert_eq!(get(ItemType::IronShovel).durability, 480);
        assert_eq!(get(ItemType::StoneShovel).right_click_action, ItemRmbAction::TillSoil);

        let d = get(ItemType::RabbitMeat);
        assert_eq!(d.satiety, 2);
        assert_eq!(d.cook_result, ItemType::RoastRabbitMeat as i32);
        assert_eq!(d.refractory_level, 1);
        assert!(d.can_be_cooked());
        assert_eq!(d.place, PlaceMode::Edible);

        let d = get(ItemType::Torch);
        assert_eq!(d.light_intensity, 30.0);
        assert_eq!(d.light_range, 12.0);
        assert!(d.warming);
        assert_eq!(d.place, PlaceMode::Entity);
        assert_eq!(d.entity_id, Some("Torch"));
        assert_eq!(d.combustibility, 0.1f32);

        let d = get(ItemType::Bag);
        assert_eq!(d.extra_slots, 4);
        assert_eq!(d.get_stack_limit(), 1);
        assert_eq!(get(ItemType::BoneMeal).fertilize_seconds, 20.0);
        assert_eq!(get(ItemType::IronOre).cook_result, ItemType::IronIngor as i32);
        assert_eq!(get(ItemType::IronOre).refractory_level, 2);
        assert_eq!(get(ItemType::ArmorTable).entity_id, Some("ArmorTable"));
        assert_eq!(get(ItemType::AmberOre).combustibility, 4.0);
        assert_eq!(get(ItemType::SpiderWeb).combustibility, 0.03f32);
        assert_eq!(get(ItemType::SeaBuchthornSprout).combustibility, 0.28f32);
    }

    #[test]
    fn faithful_source_quirks() {
        // SandMuchParts is stored under its own key but carries Type = StoneMuchParts in the C# source.
        assert_eq!(get(ItemType::SandMuchParts).item_type, ItemType::StoneMuchParts);
        // SeaBuchthornBoards carries Type = RowanBoards.
        assert_eq!(get(ItemType::SeaBuchthornBoards).item_type, ItemType::RowanBoards);
        // Group items have max_stack -1 / block None.
        assert_eq!(get(ItemType::BlocksGroup).appropriate_block, Some(&[-1][..]));
    }

    #[test]
    fn lookups() {
        assert_eq!(get_by_name("Stone Part").unwrap().item_type, ItemType::StonePart);
        assert!(try_get_by_index(0).is_none());
        assert!(try_get_by_index(9999).is_none());
        assert_eq!(try_get_by_index(41).unwrap().name, "Grass Block");
        assert!(is_tool_index(102));
        assert!(!is_tool_index(41));
        assert_eq!(resolve_armor_visual_item_index(5, true), 1002);
        assert_eq!(resolve_armor_visual_item_index(5, false), 5);
        // Shovel on grass: first def appropriate for Grass with Shovel is the Grass Block
        let d = get_by_block_tool(crate::blocks::GRASS as i32, ToolType::Shovel).unwrap();
        assert_eq!(d.item_type, ItemType::GrassBlock);
        assert!(is_tool_allowed_for(crate::blocks::STONE as i32, ToolType::Pickaxe));
        assert!(!is_tool_allowed_for(crate::blocks::STONE as i32, ToolType::Axe));
        // a block no item lists as requirement allows every tool
        assert!(is_tool_allowed_for(crate::blocks::AIR as i32, ToolType::Axe));
        assert_eq!(try_get_item_for_block(crate::blocks::DIRT as i32).unwrap().item_type, ItemType::DirtBlock);
    }

    #[test]
    fn stack_rules() {
        assert_eq!(get(ItemType::GrassBlock).get_stack_limit(), 128); // Blocks group
        assert_eq!(get(ItemType::GrassPart).get_stack_limit(), 64); // Materials
        assert_eq!(get(ItemType::RabbitMeat).get_stack_limit(), 32); // Food group beats max_stack 8
        assert_eq!(get(ItemType::StoneAxe).get_stack_limit(), 1);
        assert_eq!(get(ItemType::Torch).get_stack_limit(), 16);
        assert_eq!(get(ItemType::OakSprout).get_stack_limit(), 16);
        assert_eq!(get(ItemType::AmberOre).get_stack_limit(), 16);
        assert_eq!(get(ItemType::Campfire).get_stack_limit(), 1);
        assert_eq!(get(ItemType::BlocksGroup).get_stack_limit(), 1);
        assert_eq!(get(ItemType::MuchOakBoardsBlocks).get_stack_limit(), 8); // group None -> max_stack
        assert_eq!(get(ItemType::AssembledArmor).get_stack_limit(), 1);
        assert_eq!(get(ItemType::GrassMuchBlocks).get_stack_limit(), 1); // max(1, -1)
    }

    #[test]
    fn tools() {
        assert_eq!(tool_ability(Tool::IronAxe), 12.0);
        assert_eq!(tool_ability_by_type(ToolType::Axe), 6.0);
        assert_eq!(tool_ability_by_type(ToolType::None), 1.0);
        assert_eq!(tool_ability_for_item(get(ItemType::IronPickaxe)), 8.0);
        assert_eq!(tool_ability_for_item(get(ItemType::GrassBlock)), 1.0);
    }
}
