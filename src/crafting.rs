//! Port of `Systems/Crafting`: `CraftDataBase.cs` (recipes, alias expansion, lookups), the logic parts of
//! `ItemsGroupScript.cs` (craft counts / aggregation / variants), `CraftUnlocks.cs` (unlock set),
//! `CraftCountScript.cs` (count clamp) and the server-side craft-request validation of `PlayerInventoryNet.cs`.
//! The recipe table is generated from the C# source. No UI.
//!
//! Workstation cook parameters (campfire / clay oven) live in the entity code in C#; the values that the
//! prefabs actually serialise are provided in `CAMPFIRE` / `CLAY_OVEN` for convenience.

use crate::items::{self, ItemDefinition, ItemType};

/// `CraftingGroup`.
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CraftingGroup {
    None = -1,
    Blocks = 0,
    Tools = 1,
    Workplaces = 2,
    Materials = 3,
}

impl CraftingGroup {
    /// `Enum.GetValues(typeof(CraftingGroup))` order (None, Blocks, Tools, Workplaces, Materials).
    pub const ALL: [CraftingGroup; 5] = [CraftingGroup::None, CraftingGroup::Blocks, CraftingGroup::Tools, CraftingGroup::Workplaces, CraftingGroup::Materials];
}

/// `IngredientAlias`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum IngredientAlias {
    None = 0,
    AnyBoard = 1,
}

/// `Ingredient`: `item_type` is the raw ItemType id (`-1` for an unresolved alias).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ingredient {
    pub item_type: i32,
    pub alias: IngredientAlias,
    pub count: i32,
}

impl Ingredient {
    /// `new Ingredient(ItemType type, int count)`.
    pub fn item(t: ItemType, count: i32) -> Ingredient {
        Ingredient { item_type: t as i32, alias: IngredientAlias::None, count }
    }
    /// `new Ingredient(IngredientAlias alias, int count)`.
    pub fn alias(alias: IngredientAlias, count: i32) -> Ingredient {
        Ingredient { item_type: -1, alias, count }
    }
}

/// An ingredient as written in an `AddRecipe` call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceIngredient {
    Item(ItemType, i32),
    Alias(IngredientAlias, i32),
}

/// An `AddRecipe(...)` call (before alias expansion).
#[derive(Clone, Copy, Debug)]
pub struct SourceRecipe {
    pub output_type: ItemType,
    pub output_count: i32,
    pub group: CraftingGroup,
    pub inputs: &'static [SourceIngredient],
}

/// `Recipe` (after alias expansion).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recipe {
    pub output_type: ItemType,
    pub output_count: i32,
    pub group: CraftingGroup,
    pub inputs: Vec<Ingredient>,
}

// @@GENERATED-BEGIN (by scratch gen.py from the C# source; do not edit by hand)
pub const SOURCE_RECIPE_COUNT: usize = 35;
pub const EXPANDED_RECIPE_COUNT: usize = 45;
/// `AddRecipe(...)` calls of the C# static constructor, in order (aliases not yet expanded).
pub static SOURCE_RECIPES: [SourceRecipe; 35] = [
    SourceRecipe { output_type: ItemType::DirtBlock, output_count: 1, group: CraftingGroup::Blocks, inputs: &[SourceIngredient::Item(ItemType::DirtPart, 8)] },
    SourceRecipe { output_type: ItemType::StoneBlock, output_count: 1, group: CraftingGroup::Blocks, inputs: &[SourceIngredient::Item(ItemType::StonePart, 8)] },
    SourceRecipe { output_type: ItemType::GrassBlock, output_count: 1, group: CraftingGroup::Blocks, inputs: &[SourceIngredient::Item(ItemType::GrassPart, 2), SourceIngredient::Item(ItemType::DirtBlock, 1)] },
    SourceRecipe { output_type: ItemType::OakBoardsBlock, output_count: 1, group: CraftingGroup::Blocks, inputs: &[SourceIngredient::Item(ItemType::OakBoards, 10)] },
    SourceRecipe { output_type: ItemType::BirchBoardsBlock, output_count: 1, group: CraftingGroup::Blocks, inputs: &[SourceIngredient::Item(ItemType::BirchBoards, 10)] },
    SourceRecipe { output_type: ItemType::SandBlock, output_count: 1, group: CraftingGroup::Blocks, inputs: &[SourceIngredient::Item(ItemType::SandPart, 8)] },
    SourceRecipe { output_type: ItemType::ClayBlock, output_count: 1, group: CraftingGroup::Blocks, inputs: &[SourceIngredient::Item(ItemType::Clay, 8)] },
    SourceRecipe { output_type: ItemType::BrickBlock, output_count: 1, group: CraftingGroup::Blocks, inputs: &[SourceIngredient::Item(ItemType::Brick, 6)] },
    SourceRecipe { output_type: ItemType::PineBoardsBlock, output_count: 1, group: CraftingGroup::Blocks, inputs: &[SourceIngredient::Item(ItemType::PineBoards, 6)] },
    SourceRecipe { output_type: ItemType::SequoiaBoardsBlock, output_count: 1, group: CraftingGroup::Blocks, inputs: &[SourceIngredient::Item(ItemType::SequoiaBoards, 10)] },
    SourceRecipe { output_type: ItemType::RowanBoardsBlock, output_count: 1, group: CraftingGroup::Blocks, inputs: &[SourceIngredient::Item(ItemType::RowanBoards, 10)] },
    SourceRecipe { output_type: ItemType::SeaBuchthornBoardsBlock, output_count: 1, group: CraftingGroup::Blocks, inputs: &[SourceIngredient::Item(ItemType::SeaBuchthornBoards, 10)] },
    SourceRecipe { output_type: ItemType::QuartzBricksBlock, output_count: 1, group: CraftingGroup::Blocks, inputs: &[SourceIngredient::Item(ItemType::Quartz, 6)] },
    SourceRecipe { output_type: ItemType::StoneAxe, output_count: 1, group: CraftingGroup::Tools, inputs: &[SourceIngredient::Item(ItemType::Stick, 4), SourceIngredient::Item(ItemType::StonePart, 6), SourceIngredient::Item(ItemType::GrassPart, 6)] },
    SourceRecipe { output_type: ItemType::StoneAxe, output_count: 1, group: CraftingGroup::Tools, inputs: &[SourceIngredient::Item(ItemType::Stick, 4), SourceIngredient::Item(ItemType::StonePart, 6), SourceIngredient::Item(ItemType::Rope, 1)] },
    SourceRecipe { output_type: ItemType::StonePickaxe, output_count: 1, group: CraftingGroup::Tools, inputs: &[SourceIngredient::Item(ItemType::Stick, 4), SourceIngredient::Item(ItemType::StonePart, 4), SourceIngredient::Item(ItemType::GrassPart, 6)] },
    SourceRecipe { output_type: ItemType::StonePickaxe, output_count: 1, group: CraftingGroup::Tools, inputs: &[SourceIngredient::Item(ItemType::Stick, 4), SourceIngredient::Item(ItemType::StonePart, 4), SourceIngredient::Item(ItemType::Rope, 1)] },
    SourceRecipe { output_type: ItemType::StoneShovel, output_count: 1, group: CraftingGroup::Tools, inputs: &[SourceIngredient::Item(ItemType::Stick, 4), SourceIngredient::Item(ItemType::StonePart, 2), SourceIngredient::Item(ItemType::GrassPart, 6)] },
    SourceRecipe { output_type: ItemType::StoneShovel, output_count: 1, group: CraftingGroup::Tools, inputs: &[SourceIngredient::Item(ItemType::Stick, 4), SourceIngredient::Item(ItemType::StonePart, 2), SourceIngredient::Item(ItemType::Rope, 1)] },
    SourceRecipe { output_type: ItemType::IronAxe, output_count: 1, group: CraftingGroup::Tools, inputs: &[SourceIngredient::Item(ItemType::Stick, 4), SourceIngredient::Item(ItemType::IronIngor, 8), SourceIngredient::Item(ItemType::GrassPart, 6)] },
    SourceRecipe { output_type: ItemType::IronAxe, output_count: 1, group: CraftingGroup::Tools, inputs: &[SourceIngredient::Item(ItemType::Stick, 4), SourceIngredient::Item(ItemType::IronIngor, 8), SourceIngredient::Item(ItemType::Rope, 1)] },
    SourceRecipe { output_type: ItemType::IronPickaxe, output_count: 1, group: CraftingGroup::Tools, inputs: &[SourceIngredient::Item(ItemType::Stick, 4), SourceIngredient::Item(ItemType::IronIngor, 8), SourceIngredient::Item(ItemType::GrassPart, 6)] },
    SourceRecipe { output_type: ItemType::IronPickaxe, output_count: 1, group: CraftingGroup::Tools, inputs: &[SourceIngredient::Item(ItemType::Stick, 4), SourceIngredient::Item(ItemType::IronIngor, 8), SourceIngredient::Item(ItemType::Rope, 1)] },
    SourceRecipe { output_type: ItemType::IronShovel, output_count: 1, group: CraftingGroup::Tools, inputs: &[SourceIngredient::Item(ItemType::Stick, 4), SourceIngredient::Item(ItemType::IronIngor, 5), SourceIngredient::Item(ItemType::GrassPart, 6)] },
    SourceRecipe { output_type: ItemType::IronShovel, output_count: 1, group: CraftingGroup::Tools, inputs: &[SourceIngredient::Item(ItemType::Stick, 4), SourceIngredient::Item(ItemType::IronIngor, 5), SourceIngredient::Item(ItemType::Rope, 1)] },
    SourceRecipe { output_type: ItemType::Campfire, output_count: 1, group: CraftingGroup::Workplaces, inputs: &[SourceIngredient::Item(ItemType::Stick, 6), SourceIngredient::Alias(IngredientAlias::AnyBoard, 6)] },
    SourceRecipe { output_type: ItemType::ClayOven, output_count: 1, group: CraftingGroup::Workplaces, inputs: &[SourceIngredient::Item(ItemType::Brick, 16), SourceIngredient::Item(ItemType::Clay, 32)] },
    SourceRecipe { output_type: ItemType::Rope, output_count: 1, group: CraftingGroup::Materials, inputs: &[SourceIngredient::Item(ItemType::GrassPart, 6)] },
    SourceRecipe { output_type: ItemType::Rope, output_count: 1, group: CraftingGroup::Materials, inputs: &[SourceIngredient::Item(ItemType::SpiderWeb, 8)] },
    SourceRecipe { output_type: ItemType::Torch, output_count: 1, group: CraftingGroup::Tools, inputs: &[SourceIngredient::Item(ItemType::Stick, 2), SourceIngredient::Item(ItemType::Flint, 2), SourceIngredient::Item(ItemType::AmberOre, 1), SourceIngredient::Item(ItemType::Rope, 1)] },
    SourceRecipe { output_type: ItemType::BoneMeal, output_count: 1, group: CraftingGroup::Materials, inputs: &[SourceIngredient::Item(ItemType::Bone, 2)] },
    SourceRecipe { output_type: ItemType::BoneNeedle, output_count: 1, group: CraftingGroup::Materials, inputs: &[SourceIngredient::Item(ItemType::Bone, 1)] },
    SourceRecipe { output_type: ItemType::BoneNeedle, output_count: 1, group: CraftingGroup::Materials, inputs: &[SourceIngredient::Item(ItemType::Bone, 1)] },
    SourceRecipe { output_type: ItemType::Bag, output_count: 1, group: CraftingGroup::Tools, inputs: &[SourceIngredient::Item(ItemType::Rope, 8), SourceIngredient::Item(ItemType::Pelt, 4), SourceIngredient::Item(ItemType::BoneNeedle, 1)] },
    SourceRecipe { output_type: ItemType::ArmorTable, output_count: 1, group: CraftingGroup::Workplaces, inputs: &[SourceIngredient::Alias(IngredientAlias::AnyBoard, 32), SourceIngredient::Item(ItemType::IronIngor, 18), SourceIngredient::Item(ItemType::Rope, 8), SourceIngredient::Item(ItemType::Pelt, 8), SourceIngredient::Item(ItemType::Stick, 4)] },
];
pub static INGREDIENT_ATLAS_IDS: [(ItemType, i32); 4] = [(ItemType::DirtBlock, 0), (ItemType::DirtPart, 0), (ItemType::StoneBlock, 1), (ItemType::StonePart, 1)];
// @@GENERATED-END

/// `IngredientAliasMap[AnyBoard]`.
pub const ANY_BOARD: [ItemType; 6] = [
    ItemType::OakBoards,
    ItemType::BirchBoards,
    ItemType::PineBoards,
    ItemType::SequoiaBoards,
    ItemType::RowanBoards,
    ItemType::SeaBuchthornBoards,
];

fn resolve_options(input: Ingredient) -> Vec<Ingredient> {
    if input.alias == IngredientAlias::None {
        return vec![input];
    }
    match input.alias {
        IngredientAlias::AnyBoard => ANY_BOARD.iter().map(|t| Ingredient::item(*t, input.count)).collect(),
        IngredientAlias::None => unreachable!(),
    }
}

/// `CraftingDatabase.ExpandAliases` (cartesian expansion, same ordering as the C# loop nest).
pub fn expand_aliases(inputs: &[Ingredient]) -> Vec<Vec<Ingredient>> {
    let mut variants: Vec<Vec<Ingredient>> = vec![Vec::with_capacity(inputs.len())];
    for input in inputs {
        let options = resolve_options(*input);
        let mut next: Vec<Vec<Ingredient>> = Vec::with_capacity(variants.len() * options.len());
        for prefix in &variants {
            for o in &options {
                let mut n = Vec::with_capacity(prefix.len() + 1);
                n.extend_from_slice(prefix);
                n.push(*o);
                next.push(n);
            }
        }
        variants = next;
    }
    variants
}

/// `CraftingDatabase` (the static recipe list, built by the C# static constructor).
#[derive(Clone, Debug)]
pub struct CraftingDatabase {
    pub recipes: Vec<Recipe>,
}

impl Default for CraftingDatabase {
    fn default() -> Self {
        Self::new()
    }
}

impl CraftingDatabase {
    /// Runs every `AddRecipe` in source order (alias expansion included).
    pub fn new() -> CraftingDatabase {
        let mut recipes = Vec::new();
        for r in SOURCE_RECIPES.iter() {
            let inputs: Vec<Ingredient> = r
                .inputs
                .iter()
                .map(|i| match *i {
                    SourceIngredient::Item(t, c) => Ingredient::item(t, c),
                    SourceIngredient::Alias(a, c) => Ingredient::alias(a, c),
                })
                .collect();
            for exp in expand_aliases(&inputs) {
                recipes.push(Recipe { output_type: r.output_type, output_count: r.output_count, group: r.group, inputs: exp });
            }
        }
        CraftingDatabase { recipes }
    }

    /// `CraftingDatabase.Recipes`.
    pub fn recipes(&self) -> &[Recipe] {
        &self.recipes
    }

    /// `GetByGroup`.
    pub fn get_by_group(&self, group: CraftingGroup) -> Vec<&Recipe> {
        self.recipes.iter().filter(|r| r.group == group).collect()
    }

    /// `GetByOutput` (first recipe producing `output`).
    pub fn get_by_output(&self, output: ItemType) -> Option<&Recipe> {
        self.recipes.iter().find(|r| r.output_type == output)
    }

    /// `GetIngredAtlasID` (the C# dictionary indexer throws on a missing key -> None here).
    pub fn get_ingred_atlas_id(&self, t: ItemType) -> Option<i32> {
        INGREDIENT_ATLAS_IDS.iter().find(|(k, _)| *k == t).map(|(_, v)| *v)
    }

    /// `CraftUnlocks.IsValidRecipeOutput`.
    pub fn is_valid_recipe_output(&self, t: ItemType) -> bool {
        self.recipes.iter().any(|r| r.output_type == t)
    }

    /// `ItemsGroupScript.FillSecondGroup` data part: recipe variants per output of `group`, restricted to
    /// `unlocked` (pass `None` when `CraftUnlocks.Instance == null`), in first-seen output order.
    pub fn variants_by_output<'a>(&'a self, group: CraftingGroup, unlocked: Option<&CraftUnlocks>) -> Vec<(ItemType, Vec<&'a Recipe>)> {
        let mut out: Vec<(ItemType, Vec<&Recipe>)> = Vec::new();
        for r in self.get_by_group(group) {
            if let Some(u) = unlocked {
                if !u.is_unlocked(r.output_type) {
                    continue;
                }
            }
            if let Some(e) = out.iter_mut().find(|(t, _)| *t == r.output_type) {
                e.1.push(r);
            } else {
                out.push((r.output_type, vec![r]));
            }
        }
        out
    }
}

// ------------------------------------------------------------------ ItemsGroupScript logic

/// `ItemsGroupScript.AggregateInputsByType`: sum of counts per ingredient type, first-seen order.
pub fn aggregate_inputs_by_type(recipe: &Recipe) -> Vec<(i32, i32)> {
    let mut list: Vec<(i32, i32)> = Vec::new();
    for ingr in &recipe.inputs {
        if let Some(e) = list.iter_mut().find(|(t, _)| *t == ingr.item_type) {
            e.1 = e.1.wrapping_add(ingr.count);
        } else {
            list.push((ingr.item_type, ingr.count));
        }
    }
    list
}

/// `ItemsGroupScript.CanCraftOnce` (`get_item_count(item type id)` supplies the inventory counts).
pub fn can_craft_once(recipe: &Recipe, mut get_item_count: impl FnMut(i32) -> i32) -> bool {
    for inp in &recipe.inputs {
        if get_item_count(inp.item_type) < inp.count {
            return false;
        }
    }
    true
}

/// `ItemsGroupScript.ComputeMaxCraftable`.
pub fn compute_max_craftable(recipe: &Recipe, mut get_item_count: impl FnMut(i32) -> i32) -> i32 {
    let per_craft = aggregate_inputs_by_type(recipe);
    let mut max_crafts = i32::MAX;
    for (t, count) in per_craft {
        let have = get_item_count(t);
        let can = have / count.max(1);
        if can < max_crafts {
            max_crafts = can;
        }
    }
    if max_crafts == i32::MAX {
        0
    } else {
        max_crafts
    }
}

/// `ItemsGroupScript.HasAll`.
pub fn has_all(per_craft: &[(i32, i32)], mut get_item_count: impl FnMut(i32) -> i32) -> bool {
    per_craft.iter().all(|(t, c)| get_item_count(*t) >= *c)
}

/// `CraftRoutine` clamp: `craftsToDo = Mathf.Clamp(requested, 0, maxCraftable)` (an unparsable text means 1).
pub fn clamp_crafts_to_do(requested: i32, max_craftable: i32) -> i32 {
    requested.clamp(0, max_craftable.max(0))
}

/// `CraftCountScript.ChangeCount`. `parsed_text` = the parsed text of the input field (`int.TryParse`),
/// used only when `value == 0`. Returns the new count.
pub fn craft_count_change(current: i32, value: i32, parsed_text: Option<i32>, max_value: i32) -> i32 {
    // Mathf.Clamp(v, 1, MaxValue): when max < min Unity returns max (max applied last on the min-bounded value)
    let unity_clamp = |v: i32| {
        let mut r = v;
        if r < 1 {
            r = 1;
        }
        if r > max_value {
            r = max_value;
        }
        r
    };
    if value == 0 {
        match parsed_text {
            Some(p) => unity_clamp(p),
            None => 1,
        }
    } else {
        unity_clamp(current.wrapping_add(value))
    }
}

// ------------------------------------------------------------------ CraftUnlocks logic

/// `CraftUnlocks` unlocked set (the Unity/Mirror plumbing is not ported).
#[derive(Clone, Debug, Default)]
pub struct CraftUnlocks {
    unlocked: Vec<ItemType>,
}

impl CraftUnlocks {
    pub fn new() -> CraftUnlocks {
        CraftUnlocks { unlocked: Vec::new() }
    }
    /// `IsUnlocked`.
    pub fn is_unlocked(&self, output: ItemType) -> bool {
        self.unlocked.contains(&output)
    }
    /// `Export` (HashSet enumeration order in C# is insertion order when nothing was removed).
    pub fn export(&self) -> &[ItemType] {
        &self.unlocked
    }
    /// `Import(IEnumerable<ItemType>)`.
    pub fn import(&mut self, db: &CraftingDatabase, items: &[ItemType]) {
        self.unlocked.clear();
        for t in items {
            if db.is_valid_recipe_output(*t) && !self.unlocked.contains(t) {
                self.unlocked.push(*t);
            }
        }
    }
    /// `ImportFromIds` (adds to the existing set; ids <= 0 and non-outputs are skipped).
    pub fn import_from_ids(&mut self, db: &CraftingDatabase, ids: &[i32]) {
        for &id in ids {
            if id <= 0 {
                continue;
            }
            if let Some(t) = ItemType::from_i32(id) {
                if db.is_valid_recipe_output(t) && !self.unlocked.contains(&t) {
                    self.unlocked.push(t);
                }
            }
        }
    }
    /// `ApplyNetworkBaseline` import part (clear, then `ImportFromIds`).
    pub fn apply_baseline(&mut self, db: &CraftingDatabase, ids: &[i32]) {
        self.unlocked.clear();
        self.import_from_ids(db, ids);
    }
    /// `ScanUnlocksSafe`: unlocks every recipe output for which the inventory holds at least one of ANY
    /// ingredient. Returns the newly unlocked outputs (what `OnCraftUnlocked` is invoked with when notifying).
    pub fn scan_unlocks(&mut self, db: &CraftingDatabase, mut get_item_count: impl FnMut(i32) -> i32) -> Vec<ItemType> {
        let mut newly = Vec::new();
        for recipe in db.recipes() {
            if self.unlocked.contains(&recipe.output_type) {
                continue;
            }
            let mut has_any = false;
            for ing in &recipe.inputs {
                if get_item_count(ing.item_type) > 0 {
                    has_any = true;
                    break;
                }
            }
            if !has_any {
                continue;
            }
            self.unlocked.push(recipe.output_type);
            newly.push(recipe.output_type);
        }
        newly
    }
    /// `BuildUnlockedIds` (sorted ascending).
    pub fn build_unlocked_ids(&self) -> Vec<i32> {
        let mut ids: Vec<i32> = self.unlocked.iter().map(|t| *t as i32).collect();
        ids.sort();
        ids
    }
}

// ------------------------------------------------------------------ server craft-request validation (PlayerInventoryNet)

pub const MAX_CRAFT_INGREDIENTS_PER_REQUEST: usize = 16;
pub const MAX_CRAFTS_PER_REQUEST: i32 = 10000;

/// `PlayerInventoryNet.SafeMultiply`.
pub fn safe_multiply(a: i32, b: i32) -> i32 {
    let res = (a as i64) * (b as i64);
    if res <= 0 {
        return 0;
    }
    if res > i32::MAX as i64 {
        return i32::MAX;
    }
    res as i32
}

/// `ServerTryNormalizeCraftRequest`: merge duplicate indices (insertion order), validate ids.
pub fn normalize_craft_request(ingredient_indices: &[i32], ingredient_counts: &[i32]) -> Option<Vec<(i32, i32)>> {
    if ingredient_indices.is_empty() || ingredient_indices.len() != ingredient_counts.len() {
        return None;
    }
    if ingredient_indices.len() > MAX_CRAFT_INGREDIENTS_PER_REQUEST {
        return None;
    }
    let mut map: Vec<(i32, i32)> = Vec::new();
    for i in 0..ingredient_indices.len() {
        let index = ingredient_indices[i];
        let count = ingredient_counts[i];
        if index <= 0 || count <= 0 {
            return None;
        }
        if !has_valid_item_index(index) {
            return None;
        }
        if let Some(e) = map.iter_mut().find(|(k, _)| *k == index) {
            let sum = e.1 as i64 + count as i64;
            if sum > i32::MAX as i64 {
                return None;
            }
            e.1 = sum as i32;
        } else {
            map.push((index, count));
        }
    }
    if map.is_empty() {
        None
    } else {
        Some(map)
    }
}

/// `PlayerInventoryNet.HasValidItemIndex`.
pub fn has_valid_item_index(index: i32) -> bool {
    items::try_get_by_index(index).map(|d: &ItemDefinition| !d.name.is_empty()).unwrap_or(false)
}

/// `RecipeInputsMatch`.
pub fn recipe_inputs_match(recipe: &Recipe, normalized: &[(i32, i32)]) -> bool {
    let mut map: Vec<(i32, i32)> = Vec::new();
    for input in &recipe.inputs {
        if let Some(e) = map.iter_mut().find(|(k, _)| *k == input.item_type) {
            e.1 += input.count;
        } else {
            map.push((input.item_type, input.count));
        }
    }
    if map.len() != normalized.len() {
        return false;
    }
    for (k, v) in normalized {
        match map.iter().find(|(mk, _)| mk == k) {
            Some((_, need)) if need == v => {}
            _ => return false,
        }
    }
    true
}

/// `ServerIsCraftRecipeValid`.
pub fn is_craft_recipe_valid(db: &CraftingDatabase, output_index: i32, output_count_per_craft: i32, normalized: &[(i32, i32)]) -> bool {
    if output_index <= 0 || output_count_per_craft <= 0 {
        return false;
    }
    if !has_valid_item_index(output_index) {
        return false;
    }
    let output_type = match ItemType::from_i32(output_index) {
        Some(t) => t,
        None => return false,
    };
    let expected = output_count_per_craft.max(1);
    for recipe in db.recipes() {
        if recipe.output_type != output_type || recipe.output_count != expected {
            continue;
        }
        if recipe_inputs_match(recipe, normalized) {
            return true;
        }
    }
    false
}

/// `ServerComputeCraftsToApply`.
pub fn compute_crafts_to_apply(normalized: &[(i32, i32)], requested_crafts: i32, mut count_item: impl FnMut(i32) -> i32) -> i32 {
    let mut max_crafts = requested_crafts;
    for (k, v) in normalized {
        let available = count_item(*k);
        let possible = available / (*v).max(1);
        if possible < max_crafts {
            max_crafts = possible;
        }
        if max_crafts <= 0 {
            return 0;
        }
    }
    max_crafts
}

// ------------------------------------------------------------------ workstations (cook parameters)

/// Cook/burn parameters of a workstation entity (values serialised in the prefabs; the C# defaults differ
/// where noted in the field docs).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CookStation {
    pub entity_id: &'static str,
    /// Highest `ItemDefinition::refractory_level` the station can cook.
    pub max_refractory_level: i32,
    /// Min / max cook duration in seconds (campfire rolls uniformly in [min,max]; the oven uses a fixed time).
    pub cook_time_min_sec: f32,
    pub cook_time_max_sec: f32,
    /// Campfire `burnDurationSec`; oven `burnSecondsPerFuel`.
    pub burn_seconds: f32,
    /// Clay oven `minBurnSecondsPerFuel` (campfire: unused, 0).
    pub min_burn_seconds_per_fuel: f32,
    pub max_hp: i32,
}

/// Campfire (`Campfire.prefab`: cookTime 5..10 s, maxRefractoryLevel 1, burnDurationSec 120, maxHP 6).
pub const CAMPFIRE: CookStation = CookStation {
    entity_id: "Campfire",
    max_refractory_level: 1,
    cook_time_min_sec: 5.0,
    cook_time_max_sec: 10.0,
    burn_seconds: 120.0,
    min_burn_seconds_per_fuel: 0.0,
    max_hp: 6,
};

/// Clay oven (`ClayOven.prefab`: cookTimeSec 8 (script default 4), burnSecondsPerFuel 10, min 0.1, maxRefractoryLevel 2, maxHP 10).
pub const CLAY_OVEN: CookStation = CookStation {
    entity_id: "ClayOven",
    max_refractory_level: 2,
    cook_time_min_sec: 8.0,
    cook_time_max_sec: 8.0,
    burn_seconds: 10.0,
    min_burn_seconds_per_fuel: 0.1,
    max_hp: 10,
};

impl CookStation {
    /// `def.CanBeCooked() && def.RefractoryLevel <= maxRefractoryLevel` -> `Some(cook result)`.
    pub fn cook_result(&self, def: &ItemDefinition) -> Option<i32> {
        if def.can_be_cooked() && def.refractory_level <= self.max_refractory_level {
            Some(def.cook_result)
        } else {
            None
        }
    }
    /// Campfire `FeedFuel`: seconds added (`burnDurationSec * Clamp01(combustibility)`), capped by the caller at burnDurationSec.
    pub fn campfire_fuel_seconds(&self, combustibility: f32) -> f32 {
        self.burn_seconds * combustibility.clamp(0.0, 1.0)
    }
    /// Clay oven `ConsumeOneFuelToStartBurn`: `Max(minBurnSecondsPerFuel, burnSecondsPerFuel * Max(0.01, combustibility))`.
    pub fn oven_fuel_seconds(&self, combustibility: f32) -> f32 {
        self.min_burn_seconds_per_fuel.max(self.burn_seconds * combustibility.max(0.01))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recipe_counts_match_source() {
        assert_eq!(SOURCE_RECIPES.len(), SOURCE_RECIPE_COUNT);
        let db = CraftingDatabase::new();
        assert_eq!(db.recipes.len(), EXPANDED_RECIPE_COUNT);
        // 35 AddRecipe calls; Campfire and ArmorTable each expand x6 -> 35 + 5 + 5 = 45
        assert_eq!(SOURCE_RECIPE_COUNT, 35);
        assert_eq!(EXPANDED_RECIPE_COUNT, 45);
        if let Ok(s) = std::fs::read_to_string(r"S:\UNITY\Projects\_OldProjects\IsLands-Multiplayer\Assets\Project\Code\Systems\Crafting\CraftDataBase.cs") {
            let a = s.find("static CraftingDatabase()").unwrap();
            let n = s[a..].lines().filter(|l| l.trim_start().starts_with("AddRecipe(")).count();
            assert_eq!(n, SOURCE_RECIPE_COUNT);
        }
    }

    #[test]
    fn sample_recipes() {
        let db = CraftingDatabase::new();
        let r = &db.recipes[0];
        assert_eq!(r.output_type, ItemType::DirtBlock);
        assert_eq!(r.group, CraftingGroup::Blocks);
        assert_eq!(r.inputs, vec![Ingredient::item(ItemType::DirtPart, 8)]);

        let g = db.get_by_output(ItemType::GrassBlock).unwrap();
        assert_eq!(g.inputs, vec![Ingredient::item(ItemType::GrassPart, 2), Ingredient::item(ItemType::DirtBlock, 1)]);

        let axe: Vec<_> = db.recipes.iter().filter(|r| r.output_type == ItemType::StoneAxe).collect();
        assert_eq!(axe.len(), 2);
        assert_eq!(axe[0].inputs, vec![Ingredient::item(ItemType::Stick, 4), Ingredient::item(ItemType::StonePart, 6), Ingredient::item(ItemType::GrassPart, 6)]);
        assert_eq!(axe[1].inputs[2], Ingredient::item(ItemType::Rope, 1));

        // alias expansion: campfire has 6 variants, one per board type
        let cf: Vec<_> = db.recipes.iter().filter(|r| r.output_type == ItemType::Campfire).collect();
        assert_eq!(cf.len(), 6);
        assert_eq!(cf[0].inputs[1], Ingredient::item(ItemType::OakBoards, 6));
        assert_eq!(cf[5].inputs[1], Ingredient::item(ItemType::SeaBuchthornBoards, 6));
        assert_eq!(cf[0].group, CraftingGroup::Workplaces);

        let at: Vec<_> = db.recipes.iter().filter(|r| r.output_type == ItemType::ArmorTable).collect();
        assert_eq!(at.len(), 6);
        assert_eq!(at[2].inputs[0], Ingredient::item(ItemType::PineBoards, 32));
        assert_eq!(at[2].inputs.len(), 5);

        let bag = db.get_by_output(ItemType::Bag).unwrap();
        assert_eq!(bag.inputs, vec![Ingredient::item(ItemType::Rope, 8), Ingredient::item(ItemType::Pelt, 4), Ingredient::item(ItemType::BoneNeedle, 1)]);
        let oven = db.get_by_output(ItemType::ClayOven).unwrap();
        assert_eq!(oven.inputs, vec![Ingredient::item(ItemType::Brick, 16), Ingredient::item(ItemType::Clay, 32)]);
        assert_eq!(db.get_by_output(ItemType::IronShovel).unwrap().inputs[1], Ingredient::item(ItemType::IronIngor, 5));
        // BoneNeedle appears twice (identical duplicate in the C# source)
        assert_eq!(db.recipes.iter().filter(|r| r.output_type == ItemType::BoneNeedle).count(), 2);
        assert_eq!(db.get_by_group(CraftingGroup::Blocks).len(), 13);
        assert_eq!(db.get_by_group(CraftingGroup::Materials).len(), 5);
        assert_eq!(db.get_ingred_atlas_id(ItemType::StonePart), Some(1));
        assert_eq!(db.get_ingred_atlas_id(ItemType::Stick), None);
    }

    #[test]
    fn variants_and_counts() {
        let db = CraftingDatabase::new();
        let v = db.variants_by_output(CraftingGroup::Tools, None);
        let stone_axe = v.iter().find(|(t, _)| *t == ItemType::StoneAxe).unwrap();
        assert_eq!(stone_axe.1.len(), 2);
        let mut u = CraftUnlocks::new();
        assert!(db.variants_by_output(CraftingGroup::Tools, Some(&u)).is_empty());
        let newly = u.scan_unlocks(&db, |t| if t == ItemType::DirtPart as i32 { 3 } else { 0 });
        assert_eq!(newly, vec![ItemType::DirtBlock]);
        assert!(u.is_unlocked(ItemType::DirtBlock));
        assert_eq!(u.build_unlocked_ids(), vec![1]);

        let r = db.get_by_output(ItemType::GrassBlock).unwrap();
        let inv = |t: i32| if t == ItemType::GrassPart as i32 { 7 } else if t == ItemType::DirtBlock as i32 { 5 } else { 0 };
        assert!(can_craft_once(r, inv));
        assert_eq!(compute_max_craftable(r, inv), 3);
        assert_eq!(clamp_crafts_to_do(10, 3), 3);
        assert_eq!(craft_count_change(1, 0, None, 128), 1);
        assert_eq!(craft_count_change(1, 5, None, 128), 6);
        assert_eq!(craft_count_change(1, 0, Some(500), 128), 128);
        assert_eq!(craft_count_change(1, -5, None, 128), 1);
    }

    #[test]
    fn server_validation() {
        let db = CraftingDatabase::new();
        let n = normalize_craft_request(&[ItemType::DirtPart as i32], &[8]).unwrap();
        assert!(is_craft_recipe_valid(&db, ItemType::DirtBlock as i32, 1, &n));
        assert!(!is_craft_recipe_valid(&db, ItemType::DirtBlock as i32, 2, &n));
        let n2 = normalize_craft_request(&[ItemType::DirtPart as i32, ItemType::DirtPart as i32], &[4, 4]).unwrap();
        assert_eq!(n2, vec![(ItemType::DirtPart as i32, 8)]);
        assert!(normalize_craft_request(&[], &[]).is_none());
        assert!(normalize_craft_request(&[1, 2], &[1]).is_none());
        assert!(normalize_craft_request(&[9999], &[1]).is_none());
        assert_eq!(safe_multiply(i32::MAX, 2), i32::MAX);
        assert_eq!(safe_multiply(-1, 5), 0);
        assert_eq!(compute_crafts_to_apply(&n, 100, |_| 20), 2);
    }

    #[test]
    fn stations() {
        let rabbit = items::get(ItemType::RabbitMeat);
        assert_eq!(CAMPFIRE.cook_result(rabbit), Some(ItemType::RoastRabbitMeat as i32));
        assert_eq!(CAMPFIRE.cook_result(items::get(ItemType::IronOre)), None);
        assert_eq!(CLAY_OVEN.cook_result(items::get(ItemType::IronOre)), Some(ItemType::IronIngor as i32));
        assert_eq!(CLAY_OVEN.oven_fuel_seconds(1.5), 15.0);
        assert_eq!(CAMPFIRE.campfire_fuel_seconds(4.0), 120.0);
    }
}
