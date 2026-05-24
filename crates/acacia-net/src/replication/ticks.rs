//! Per-slot replication ticks.
//!
//! the design notes anticipates a per-slot change-tick column for delta
//! replication; the spec (the design notes) specifies that the
//! upgrade lives in the replication module rather than in `acacia-ecs`. This
//! module provides exactly that storage.
//!
//! The replication module owns one `u32` per (replicated component type,
//! archetype, row). Whenever an archetype's dirty bit for a slot is observed
//! to be set, the corresponding tick is bumped to the current
//! `ReplicationClock`. Unlike the ECS dirty bitset (cleared at every phase
//! boundary), the tick column persists for the whole tick, so `NetSync`
//! running in `LateUpdate` still sees mutations performed in `Update` and
//! `FixedUpdate`.
//!
//! Tick zero is the "never observed" sentinel. The first real tick is 1.
//!
//! The clock advances at the start of `NetSync`. Concurrent ECS writes during
//! the tick set the dirty bit (as always); `NetSync` runs after `Update` /
//! `LateUpdate` system bodies in `LateUpdate` exclusive-system order and
//! consumes the dirty bits, advancing the per-slot tick column.

use std::collections::HashMap;

use acacia_core::{ArchetypeId, ComponentTypeId, Resource};

use crate::replication::wire::ReplicatedTypeId;

/// Monotonic clock the server uses to tag replication batches.
///
/// Starts at 1. Advances each frame just before `net_sync` collects deltas.
pub struct ReplicationClock {
    tick: u32,
}

impl ReplicationClock {
    pub(crate) fn new() -> Self {
        // Tick 0 is "never". First real tick is 1.
        Self { tick: 0 }
    }

    /// Advance to the next tick and return its value. Called once per frame
    /// at the start of `net_sync`.
    pub fn advance(&mut self) -> u32 {
        self.tick = self.tick.wrapping_add(1);
        // Skip 0 so it remains "never" after a u32 wraparound (which is ~828
        // hours at 1440 Hz; we still cap the sentinel out of paranoia).
        if self.tick == 0 {
            self.tick = 1;
        }
        self.tick
    }

    /// Read the current tick without advancing.
    pub fn current(&self) -> u32 {
        self.tick
    }
}

impl Default for ReplicationClock {
    fn default() -> Self {
        Self::new()
    }
}

impl Resource for ReplicationClock {}

// ---------------------------------------------------------------------------
// Per-slot tick column storage.
// ---------------------------------------------------------------------------

/// One column of per-slot change ticks, sized to match an archetype table.
/// Index parallels the archetype's row order.
#[derive(Default)]
pub struct TickColumn {
    ticks: Vec<u32>,
}

impl TickColumn {
    pub fn new() -> Self {
        Self { ticks: Vec::new() }
    }

    /// Resize the column to match an archetype that has grown / shrunk.
    /// New slots are initialised to `0` (never observed).
    pub fn resize(&mut self, len: usize) {
        if self.ticks.len() < len {
            self.ticks.resize(len, 0);
        } else if self.ticks.len() > len {
            self.ticks.truncate(len);
        }
    }

    pub fn len(&self) -> usize {
        self.ticks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ticks.is_empty()
    }

    pub fn get(&self, row: usize) -> u32 {
        self.ticks.get(row).copied().unwrap_or(0)
    }

    pub fn set(&mut self, row: usize, tick: u32) {
        if row >= self.ticks.len() {
            self.ticks.resize(row + 1, 0);
        }
        self.ticks[row] = tick;
    }
}

/// Storage of per-(component, archetype, row) replication ticks.
///
/// Keyed by `(ComponentTypeId, ArchetypeId)` so we only allocate columns for
/// archetypes that actually contain a replicated type. The ECS keeps its
/// dirty bitset; this module reads that bitset and advances ticks here.
pub struct ReplicationTicks {
    columns: HashMap<(ComponentTypeId, ArchetypeId), TickColumn>,
    /// Reverse lookup: wire id -> Rust `ComponentTypeId`. Used by the apply
    /// path so an incoming `DeltaEntry { type_id }` can be resolved against
    /// the replication registry.
    wire_to_rust: HashMap<ReplicatedTypeId, ComponentTypeId>,
}

impl ReplicationTicks {
    pub(crate) fn new() -> Self {
        Self {
            columns: HashMap::new(),
            wire_to_rust: HashMap::new(),
        }
    }

    pub fn register_wire_id(&mut self, wire: ReplicatedTypeId, rust: ComponentTypeId) {
        self.wire_to_rust.insert(wire, rust);
    }

    pub fn rust_id_for(&self, wire: ReplicatedTypeId) -> Option<ComponentTypeId> {
        self.wire_to_rust.get(&wire).copied()
    }

    /// Get-or-create the tick column for `(component, archetype)` and
    /// optionally resize it to `len`.
    pub fn column_mut(
        &mut self,
        component: ComponentTypeId,
        archetype: ArchetypeId,
        len: usize,
    ) -> &mut TickColumn {
        let col = self
            .columns
            .entry((component, archetype))
            .or_insert_with(TickColumn::new);
        col.resize(len);
        col
    }

    /// Read-only access. Returns `None` when no column exists yet for this
    /// archetype (i.e. nothing of this type has been observed there).
    pub fn column(
        &self,
        component: ComponentTypeId,
        archetype: ArchetypeId,
    ) -> Option<&TickColumn> {
        self.columns.get(&(component, archetype))
    }
}

impl Default for ReplicationTicks {
    fn default() -> Self {
        Self::new()
    }
}

impl Resource for ReplicationTicks {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_advances_past_zero() {
        let mut clock = ReplicationClock::new();
        assert_eq!(clock.current(), 0);
        assert_eq!(clock.advance(), 1);
        assert_eq!(clock.advance(), 2);
        assert_eq!(clock.current(), 2);
    }

    #[test]
    fn tick_column_resize_zero_fills() {
        let mut col = TickColumn::new();
        col.resize(4);
        assert_eq!(col.len(), 4);
        for i in 0..4 {
            assert_eq!(col.get(i), 0);
        }
    }

    #[test]
    fn tick_column_set_and_get() {
        let mut col = TickColumn::new();
        col.resize(3);
        col.set(1, 42);
        assert_eq!(col.get(0), 0);
        assert_eq!(col.get(1), 42);
        assert_eq!(col.get(2), 0);
    }
}
