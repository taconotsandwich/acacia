//! The mounted identity table that names an action's source.
//!
//! `UiElementId` is opaque: a slot into this table plus the mount generation
//! of the occupant that slot refers to. Slots are handed out from one counter
//! so an identity is unique across canvases, and the generation moves on every
//! remount, so an identity captured before a remount names nothing afterwards
//! instead of addressing an unrelated element.

use std::collections::HashMap;

use acacia_core::Entity;
use acacia_ui_api::UiElementId;

pub(super) struct UiMountedIdentities {
    slots: HashMap<(Entity, u32), u64>,
    generations: HashMap<Entity, u32>,
    next_slot: u64,
}

impl UiMountedIdentities {
    pub(super) fn new() -> Self {
        Self {
            slots: HashMap::new(),
            generations: HashMap::new(),
            // Slot zero is never handed out: slot zero at generation zero is
            // the reserved empty identity.
            next_slot: 1,
        }
    }

    /// Identity of `node` in `canvas`, allocating its slot on first use.
    pub(super) fn identify(&mut self, canvas: Entity, node: u32) -> UiElementId {
        let generation = self.generation(canvas);
        let next_slot = &mut self.next_slot;
        let slot = *self.slots.entry((canvas, node)).or_insert_with(|| {
            let slot = *next_slot;
            *next_slot += 1;
            slot
        });
        UiElementId::new(slot, generation)
    }

    /// Begin a new mount of `canvas`, retiring the identities the previous
    /// mount handed out, and answer the generation the new mount runs at.
    pub(super) fn mount(&mut self, canvas: Entity) -> u32 {
        self.slots.retain(|(owner, _), _| *owner != canvas);
        let generation = self.generations.entry(canvas).or_insert(0);
        *generation = generation.saturating_add(1);
        *generation
    }

    /// The generation `canvas` is mounted at. A canvas that has never mounted
    /// is at generation zero, the generation no identity of it is valid at.
    pub(super) fn generation(&self, canvas: Entity) -> u32 {
        self.generations.get(&canvas).copied().unwrap_or(0)
    }

    /// Release everything an unmounted canvas held.
    pub(super) fn unmount(&mut self, canvas: Entity) {
        self.slots.retain(|(owner, _), _| *owner != canvas);
        self.generations.remove(&canvas);
    }
}
