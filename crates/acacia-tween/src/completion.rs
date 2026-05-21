//! CompletionTable and TweenCompleted event (see spec 7f §4.9-4.10).

use acacia_core::Entity;
use acacia_ecs::event::Event;
use acacia_ecs::Resource;

use crate::pool::TweenId;

/// Fired when a tween completes. Carries the tween's id, the target entity,
/// and the completion-callback handle reserved at creation time.
///
/// `callback_id` is `0` when no callback was attached (i.e. the tween was
/// created with `completion == u32::MAX`).
#[derive(Clone, Copy, Debug)]
pub struct TweenCompleted {
    pub tween_id: TweenId,
    pub entity: Entity,
    pub callback_id: u64,
}

impl Event for TweenCompleted {}

/// Fixed-capacity side table mapping completion indices to opaque callback
/// handles. The runtime never invokes the callbacks directly; it only resolves
/// the handle and forwards it to the C# bridge via [`TweenCompleted`].
///
/// All methods tolerate `capacity == 0`: `reserve` returns `u32::MAX` and
/// `take` returns `None`. This keeps the plugin usable in tests that do not
/// pre-size the table.
pub struct CompletionTable {
    slots: Vec<Option<u64>>,
    free_list: Vec<u32>,
    live: u32,
    capacity: u32,
}

impl CompletionTable {
    /// Allocate a table with `capacity` slots. All slots start empty; the free
    /// list is reverse-sorted so `pop()` yields `0..capacity` in ascending
    /// order.
    pub fn new(capacity: u32) -> Self {
        let cap = capacity as usize;
        let mut slots = Vec::with_capacity(cap);
        slots.resize_with(cap, || None);
        let free_list: Vec<u32> = (0..capacity).rev().collect();
        Self {
            slots,
            free_list,
            live: 0,
            capacity,
        }
    }

    /// Claim a slot and store `callback_id`. Returns `u32::MAX` when the table
    /// is full or has zero capacity.
    pub fn reserve(&mut self, callback_id: u64) -> u32 {
        let Some(index) = self.free_list.pop() else {
            return u32::MAX;
        };
        let i = index as usize;
        self.slots[i] = Some(callback_id);
        self.live += 1;
        index
    }

    /// Take the callback handle at `index`, leaving the slot empty and pushing
    /// the index back to the free list. Returns `None` when the index is out
    /// of range or already empty.
    pub fn take(&mut self, index: u32) -> Option<u64> {
        if index >= self.capacity {
            return None;
        }
        let i = index as usize;
        let callback = self.slots[i].take()?;
        self.free_list.push(index);
        self.live -= 1;
        Some(callback)
    }

    /// Number of currently-reserved slots.
    #[inline]
    pub fn live(&self) -> u32 {
        self.live
    }

    /// Total slot capacity. Fixed at construction.
    #[inline]
    pub fn capacity(&self) -> u32 {
        self.capacity
    }
}

impl Resource for CompletionTable {}
