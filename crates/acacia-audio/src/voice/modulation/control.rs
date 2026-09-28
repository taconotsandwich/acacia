use super::{MAX_MODULATORS, Modulator};
use crate::{AudioError, AudioEventId, VoiceId};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ModulatorOwner {
    Voice(VoiceId),
    Event(AudioEventId),
}

/// An installed modulator. Replacement, removal, preset application or owner
/// retirement invalidates it, even when a replacement has the same definition.
/// Event handles survive stop/start while the instance retains its slots.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ModulatorHandle {
    pub(crate) id: u64,
    pub(crate) owner: ModulatorOwner,
    pub(crate) slot: usize,
}

impl ModulatorHandle {
    pub fn owner(self) -> ModulatorOwner {
        self.owner
    }

    pub fn slot(self) -> usize {
        self.slot
    }

    pub(crate) fn resolve(self, value: Option<ModulatorSlot>) -> Result<Modulator, AudioError> {
        value
            .filter(|value| value.id == self.id)
            .map(|value| value.definition)
            .ok_or_else(invalid_handle)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ModulatorSlot {
    id: u64,
    pub definition: Modulator,
}

impl ModulatorSlot {
    pub fn new(definition: Modulator) -> Self {
        let id = NEXT_ID
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
            .expect("modulator identity exhausted");
        Self { id, definition }
    }

    pub fn handle(self, owner: ModulatorOwner, slot: usize) -> ModulatorHandle {
        ModulatorHandle {
            id: self.id,
            owner,
            slot,
        }
    }
}

pub(crate) fn invalid_handle() -> AudioError {
    AudioError::InvalidParameter {
        name: "modulator handle",
        reason: "unknown, stale or belongs to a different owner",
    }
}

pub(crate) fn validate_slot(slot: usize) -> Result<(), AudioError> {
    if slot < MAX_MODULATORS {
        Ok(())
    } else {
        Err(AudioError::InvalidParameter {
            name: "modulator slot",
            reason: "must be in 0..8",
        })
    }
}
