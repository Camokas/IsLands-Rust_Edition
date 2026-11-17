//! Player inventory (`PlayerInventorySystem`): 8 hotbar slots (`miniSlots`) followed by 16 bag slots
//! (`fullSlots`). Stacking follows `AddItem`: first top up the stacks of the same item (up to the stack limit),
//! then fill empty slots in index order. The hotbar's active slot wraps when scrolled (`ScrollActiveSlot`).
//!
//! Not yet: bag items (expanding slots), tool durability, item instances (armour data), networking.
use crate::items::{self, ItemDefinition};

/// `miniSlots` (hotbar) of the prefab.
pub const HOTBAR_SLOTS: usize = 8;
/// `fullSlots` (bag) of the prefab.
pub const BAG_SLOTS: usize = 16;
/// Base slot count (`TotalSlots`).
pub const TOTAL_SLOTS: usize = HOTBAR_SLOTS + BAG_SLOTS;

/// One stack: an item (`ItemType` id) and its count.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stack {
    pub item: i32,
    pub count: i32,
}

/// Stack limit of an item (`GetStackLimit`), 1 for unknown ids.
pub fn stack_limit(item: i32) -> i32 {
    items::try_get_by_index(item).map(items::item_stack_resolve).unwrap_or(1).max(1)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inventory {
    slots: Vec<Option<Stack>>,
    active: usize,
}

impl Default for Inventory {
    fn default() -> Self {
        Self::new()
    }
}

impl Inventory {
    pub fn new() -> Self {
        Self { slots: vec![None; TOTAL_SLOTS], active: 0 }
    }

    pub fn slot(&self, index: usize) -> Option<Stack> {
        self.slots.get(index).copied().flatten()
    }

    pub fn set_slot(&mut self, index: usize, stack: Option<Stack>) {
        if let Some(s) = self.slots.get_mut(index) {
            *s = stack.filter(|s| s.count > 0);
        }
    }

    pub fn active_slot(&self) -> usize {
        self.active
    }

    /// `SetActiveSlot`: only hotbar indices are valid.
    pub fn set_active(&mut self, index: usize) {
        self.active = index.min(HOTBAR_SLOTS - 1);
    }

    /// `ScrollActiveSlot`: a positive value moves to the previous slot, a negative one to the next, wrapping.
    pub fn scroll(&mut self, value: i32) {
        if value == 0 {
            return;
        }
        let step: i64 = if value > 0 { -1 } else { 1 };
        let n = HOTBAR_SLOTS as i64;
        self.active = ((self.active as i64 + step).rem_euclid(n)) as usize;
    }

    /// The active hotbar stack.
    pub fn active_stack(&self) -> Option<Stack> {
        self.slot(self.active)
    }

    /// `AddItem`: returns how many items did not fit.
    pub fn add(&mut self, item: i32, count: i32) -> i32 {
        let mut remaining = count.max(0);
        if remaining == 0 {
            return 0;
        }
        let max = stack_limit(item);
        for s in self.slots.iter_mut().flatten() {
            if remaining == 0 {
                break;
            }
            if s.item == item && s.count < max {
                let add = remaining.min(max - s.count);
                s.count += add;
                remaining -= add;
            }
        }
        for slot in self.slots.iter_mut() {
            if remaining == 0 {
                break;
            }
            if slot.is_none() {
                let add = remaining.min(max);
                *slot = Some(Stack { item, count: add });
                remaining -= add;
            }
        }
        remaining
    }

    /// Removes up to `count` items from a slot; returns what was removed.
    pub fn take_from(&mut self, index: usize, count: i32) -> i32 {
        let Some(Some(s)) = self.slots.get_mut(index) else { return 0 };
        let taken = count.clamp(0, s.count);
        s.count -= taken;
        if s.count == 0 {
            self.slots[index] = None;
        }
        taken
    }

    /// Removes one item from the active slot (`UseActiveSlot`), returns whether it succeeded.
    pub fn use_active(&mut self) -> bool {
        self.take_from(self.active, 1) == 1
    }

    /// Swaps two slots (`SetItemToSlot` / drag and drop without merging).
    pub fn swap(&mut self, a: usize, b: usize) {
        if a < self.slots.len() && b < self.slots.len() {
            self.slots.swap(a, b);
        }
    }

    /// Definition of the active item, if any.
    pub fn active_item(&self) -> Option<&'static ItemDefinition> {
        self.active_stack().and_then(|s| items::try_get_by_index(s.item))
    }

    /// Total count of an item in the whole inventory (`GetItemCount`).
    pub fn count_of(&self, item: i32) -> i32 {
        self.slots.iter().flatten().filter(|s| s.item == item).map(|s| s.count).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The first stackable item (limit > 1) and an item with a different id.
    fn stackable() -> (i32, i32) {
        let ids: Vec<i32> = items::all_definitions().map(|d| d.item_type as i32).filter(|&id| stack_limit(id) > 1).collect();
        (ids[0], ids[1])
    }

    #[test]
    fn adds_into_empty_slots_in_order() {
        let (a, _) = stackable();
        let mut inv = Inventory::new();
        assert_eq!(inv.add(a, 5), 0);
        assert_eq!(inv.slot(0), Some(Stack { item: a, count: 5 }));
        assert!(inv.slot(1).is_none());
    }

    #[test]
    fn tops_up_existing_stacks_before_new_slots() {
        let (a, _) = stackable();
        let max = stack_limit(a);
        let mut inv = Inventory::new();
        inv.add(a, 3);
        inv.add(a, max);
        assert_eq!(inv.slot(0).unwrap().count, max);
        assert_eq!(inv.slot(1).unwrap().count, 3);
    }

    #[test]
    fn returns_what_does_not_fit() {
        let (a, _) = stackable();
        let max = stack_limit(a);
        let mut inv = Inventory::new();
        let total = (TOTAL_SLOTS as i32) * max;
        assert_eq!(inv.add(a, total + 7), 7);
        assert_eq!(inv.count_of(a), total);
    }

    #[test]
    fn take_and_swap() {
        let (a, b) = stackable();
        let mut inv = Inventory::new();
        inv.add(a, 4);
        assert_eq!(inv.take_from(0, 9), 4);
        assert!(inv.slot(0).is_none());
        inv.add(a, 2);
        inv.add(b, 1);
        inv.swap(0, 1);
        assert_eq!(inv.slot(0), Some(Stack { item: b, count: 1 }));
        assert_eq!(inv.slot(1), Some(Stack { item: a, count: 2 }));
    }

    #[test]
    fn active_slot_wraps_like_scroll() {
        let mut inv = Inventory::new();
        inv.scroll(1);
        assert_eq!(inv.active_slot(), HOTBAR_SLOTS - 1);
        inv.scroll(-1);
        assert_eq!(inv.active_slot(), 0);
        inv.set_active(99);
        assert_eq!(inv.active_slot(), HOTBAR_SLOTS - 1);
    }
}
