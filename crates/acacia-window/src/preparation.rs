use std::collections::BTreeMap;

use acacia_ecs::{Resource, World};

use acacia_core::WindowId;

/// Native hosts defer a window's first frame until its content owner has
/// prepared it. Checks only inspect published state; they must never wait.
#[derive(Default)]
pub struct WindowPreparation {
    pending: BTreeMap<WindowId, fn(&World, WindowId) -> bool>,
}

impl Resource for WindowPreparation {}

impl WindowPreparation {
    pub fn defer(&mut self, id: WindowId, ready: fn(&World, WindowId) -> bool) {
        self.pending.insert(id, ready);
    }

    pub fn contains(&self, id: WindowId) -> bool {
        self.pending.contains_key(&id)
    }

    pub fn is_ready(&self, world: &World, id: WindowId) -> bool {
        self.pending.get(&id).is_none_or(|ready| ready(world, id))
    }

    /// A successful first present releases the native window for showing.
    pub fn presented(&mut self, id: WindowId) -> bool {
        self.pending.remove(&id).is_some()
    }

    pub fn forget(&mut self, id: WindowId) {
        self.pending.remove(&id);
    }
}
