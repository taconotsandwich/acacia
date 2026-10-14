//! Generational tween slot pool: TweenPool, TweenId, TweenData, TweenValue (see spec 7f §4.5-4.7).

pub use crate::value::TweenValue;
use acacia_core::Entity;

use crate::ease::EaseKind;
use crate::property::TweenProperty;

/// Generational handle into a [`TweenPool`]. See spec 7f §4.6.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TweenId {
    pub index: u32,
    pub generation: u32,
}

impl TweenId {
    /// Sentinel returned by `TweenPool::alloc` when the pool is full.
    pub const INVALID: Self = Self {
        index: u32::MAX,
        generation: u32::MAX,
    };

    /// `true` iff this id is not the [`INVALID`](Self::INVALID) sentinel.
    #[inline]
    pub fn is_valid(&self) -> bool {
        *self != Self::INVALID
    }
}

/// Loop semantics for a tween. See spec 7f §4.4.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub enum LoopMode {
    Once,
    /// Repeat `n` times; `0` means infinite.
    Loop(u32),
    /// Alternate direction each iteration; `0` means infinite.
    PingPong(u32),
}

impl LoopMode {
    pub fn directional_legs(self) -> Option<u64> {
        match self {
            Self::Once => Some(1),
            Self::Loop(0) | Self::PingPong(0) => None,
            Self::Loop(count) => Some(u64::from(count)),
            Self::PingPong(count) => Some(u64::from(count) * 2),
        }
    }
}

/// Lifecycle phase of a tween slot. See spec 7f §4.5.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum TweenState {
    Active = 0,
    Paused = 1,
    Delayed = 2,
}

/// Per-slot tween state. See spec 7f §4.5.
#[derive(Clone, Copy, Debug)]
pub struct TweenData {
    pub entity: Entity,
    pub property: TweenProperty,
    pub value_from: TweenValue,
    pub value_to: TweenValue,
    pub elapsed: f64,
    pub duration: f32,
    pub ease_fn: fn(f32) -> f32,
    pub ease_kind: EaseKind,
    pub loop_mode: LoopMode,
    /// Current iteration index; advanced by the tween system on each cycle.
    pub loop_count: u64,
    /// Initial pause before interpolation starts.
    pub delay: f32,
    /// Index into `CompletionTable`; `u32::MAX` means no callback.
    pub completion: u32,
    pub state: TweenState,
}

/// Fixed-capacity generational slot pool for tweens. See spec 7f §4.7.
///
/// `alloc` / `free` are O(1) with no heap allocation after construction.
pub struct TweenPool {
    /// `None` marks a dead slot. Stays allocated so the backing storage never
    /// shrinks or grows after construction.
    slots: Vec<Option<TweenData>>,
    generations: Vec<u32>,
    free_list: Vec<u32>,
    live_count: u32,
    capacity: u32,
}

impl TweenPool {
    /// Allocate a pool of `capacity` slots. All slots start dead with
    /// generation `0` and are queued in the free list in ascending order so
    /// `alloc` pops the lowest free index first.
    pub fn new(capacity: u32) -> Self {
        let cap = capacity as usize;
        let mut slots = Vec::with_capacity(cap);
        slots.resize_with(cap, || None);
        let generations = vec![0u32; cap];
        // Reverse-extend so popping from the back yields 0, 1, 2, ...
        let free_list: Vec<u32> = (0..capacity).rev().collect();
        Self {
            slots,
            generations,
            free_list,
            live_count: 0,
            capacity,
        }
    }

    /// Claim a slot from the free list. Returns [`TweenId::INVALID`] when the
    /// pool is full.
    pub fn alloc(&mut self, mut data: TweenData) -> TweenId {
        if !data.duration.is_finite()
            || data.duration < 0.0
            || !data.delay.is_finite()
            || data.delay < 0.0
            || !data.elapsed.is_finite()
            || data.elapsed < 0.0
            || (data.duration == 0.0 && data.loop_mode.directional_legs().is_none())
            || data.value_from.kind() != data.property.value_kind()
            || data.value_to.kind() != data.property.value_kind()
        {
            return TweenId::INVALID;
        }
        let (Some(from), Some(to)) = (data.value_from.validated(), data.value_to.validated())
        else {
            return TweenId::INVALID;
        };
        data.value_from = from;
        data.value_to = to;
        let Some(index) = self.free_list.pop() else {
            return TweenId::INVALID;
        };
        let i = index as usize;
        self.slots[i] = Some(data);
        self.live_count += 1;
        TweenId {
            index,
            generation: self.generations[i],
        }
    }

    /// Free a slot by generation-checked index. Returns `false` if the id is
    /// out of range, stale, or refers to an already-dead slot.
    pub fn free(&mut self, id: TweenId) -> bool {
        if id.index >= self.capacity {
            return false;
        }
        let i = id.index as usize;
        if self.generations[i] != id.generation || self.slots[i].is_none() {
            return false;
        }
        self.slots[i] = None;
        self.generations[i] = self.generations[i].wrapping_add(1);
        self.free_list.push(id.index);
        self.live_count -= 1;
        true
    }

    /// Generation-checked shared access to a slot.
    pub fn get(&self, id: TweenId) -> Option<&TweenData> {
        if id.index >= self.capacity {
            return None;
        }
        let i = id.index as usize;
        if self.generations[i] != id.generation {
            return None;
        }
        self.slots[i].as_ref()
    }

    /// Generation-checked mutable access to a slot.
    pub fn get_mut(&mut self, id: TweenId) -> Option<&mut TweenData> {
        if id.index >= self.capacity {
            return None;
        }
        let i = id.index as usize;
        if self.generations[i] != id.generation {
            return None;
        }
        self.slots[i].as_mut()
    }

    /// Number of allocated (live) slots.
    #[inline]
    pub fn live_count(&self) -> u32 {
        self.live_count
    }

    /// Total slot capacity. Fixed at construction.
    #[inline]
    pub fn capacity(&self) -> u32 {
        self.capacity
    }

    /// Iterate live slots, yielding the current [`TweenId`] alongside each
    /// mutable [`TweenData`]. Dead slots are skipped.
    pub fn iter_live_mut(&mut self) -> impl Iterator<Item = (TweenId, &mut TweenData)> {
        let generations = &self.generations;
        self.slots
            .iter_mut()
            .enumerate()
            .filter_map(move |(i, slot)| {
                slot.as_mut().map(|data| {
                    let id = TweenId {
                        index: i as u32,
                        generation: generations[i],
                    };
                    (id, data)
                })
            })
    }
}

impl acacia_ecs::Resource for TweenPool {}

#[cfg(test)]
#[path = "tests/pool/mod.rs"]
mod tests;
