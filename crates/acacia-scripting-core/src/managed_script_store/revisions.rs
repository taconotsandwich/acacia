use std::sync::atomic::{AtomicU64, Ordering};

use super::ManagedScriptStore;

static NEXT_STORE_INSTANCE: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ManagedScriptStoreRevisions {
    instance: u64,
    topology: u64,
    dispatch_state: u64,
}

impl ManagedScriptStoreRevisions {
    fn for_new_store() -> Self {
        let instance = loop {
            let candidate = NEXT_STORE_INSTANCE.fetch_add(1, Ordering::Relaxed);
            if candidate != 0 {
                break candidate;
            }
        };
        Self {
            instance,
            topology: 0,
            dispatch_state: 0,
        }
    }

    pub fn instance(self) -> u64 {
        self.instance
    }

    pub fn topology(self) -> u64 {
        self.topology
    }

    pub fn dispatch_state(self) -> u64 {
        self.dispatch_state
    }
}

impl Default for ManagedScriptStore {
    fn default() -> Self {
        Self {
            entities: Default::default(),
            insertion_order: Vec::new(),
            insertion_positions: Default::default(),
            insertion_tombstones: 0,
            len: 0,
            revisions: ManagedScriptStoreRevisions::for_new_store(),
            next_attachment_identity: 0,
            next_insertion_sequence: 0,
        }
    }
}

impl ManagedScriptStore {
    pub fn revisions(&self) -> ManagedScriptStoreRevisions {
        self.revisions
    }

    pub fn topology_revision(&self) -> u64 {
        self.revisions.topology
    }

    pub fn dispatch_state_revision(&self) -> u64 {
        self.revisions.dispatch_state
    }

    pub(super) fn bump_topology_revision(&mut self) {
        self.revisions.topology = self.revisions.topology.wrapping_add(1);
        if self.revisions.topology == 0 {
            self.revisions.topology = 1;
        }
    }

    pub(crate) fn bump_dispatch_state_revision(&mut self) {
        self.revisions.dispatch_state = self.revisions.dispatch_state.wrapping_add(1);
        if self.revisions.dispatch_state == 0 {
            self.revisions.dispatch_state = 1;
        }
    }
}
