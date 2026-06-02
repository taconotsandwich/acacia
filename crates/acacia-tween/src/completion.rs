//! CompletionTable and TweenCompleted event (see spec 7f §4.9-4.10).
//!
//! [`CompletionQueueFfi`] is a parallel queue that mirrors `TweenCompleted`
//! events for the FFI bridge. It exists alongside the ECS event so script
//! callers can drain completion handles between frames without subscribing to
//! the typed event channel.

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

/// Parallel FFI completion record. The script bridge drains these via
/// `acacia_tween_drain_completions` and dispatches the matching managed
/// callback by `callback_id`.
#[derive(Clone, Copy, Debug)]
pub struct TweenCompletedFfiEntry {
    pub tween_id_index: u32,
    pub tween_id_generation: u32,
    pub entity_bits: u64,
    pub callback_id: u64,
}

/// World-side queue of completed-tween records exposed to FFI. The tween system
/// pushes one entry per finished tween that had a registered callback; the FFI
/// `drain_completions` entry point copies entries out in FIFO order.
#[derive(Default)]
pub struct CompletionQueueFfi {
    pub pending: Vec<TweenCompletedFfiEntry>,
}

impl Resource for CompletionQueueFfi {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reserve_on_full_table_returns_sentinel() {
        let mut t = CompletionTable::new(0);
        assert_eq!(t.reserve(7), u32::MAX);
        assert_eq!(t.live(), 0);
        assert_eq!(t.capacity(), 0);
    }

    #[test]
    fn reserve_take_round_trip_tracks_live() {
        let mut t = CompletionTable::new(2);
        assert_eq!(t.capacity(), 2);
        assert_eq!(t.live(), 0);

        let i = t.reserve(42);
        assert_ne!(i, u32::MAX);
        assert_eq!(t.live(), 1);

        assert_eq!(t.take(i), Some(42));
        assert_eq!(t.live(), 0);
    }

    #[test]
    fn take_out_of_range_returns_none() {
        let mut t = CompletionTable::new(2);
        assert_eq!(t.take(5), None);
    }
}
