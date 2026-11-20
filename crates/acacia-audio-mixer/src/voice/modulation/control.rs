use super::{MAX_MODULATORS, Modulator};
use crate::AudioEventId;
use acacia_audio_core::{AudioError, VoiceId};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

fn next_id() -> u64 {
    NEXT_ID
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
        .expect("modulator identity exhausted")
}

/// A render-thread modulator operation; a combined restart/release is atomic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ModulatorAction {
    Restart { release: bool },
    Release,
}

impl ModulatorAction {}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct ControlRequest {
    revision: u64,
    restart: u64,
    released: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ModulatorOwner {
    Voice(VoiceId),
    Event(AudioEventId),
    Bus(acacia_audio_core::BusId),
}

/// An installed modulator. Replacement, removal, target effect retirement, preset application or owner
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
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ModulatorSlot {
    id: u64,
    pub definition: Modulator,
    control: ControlRequest,
}

impl ModulatorSlot {
    pub fn new(definition: Modulator) -> Self {
        Self {
            id: next_id(),
            definition,
            control: Default::default(),
        }
    }

    pub fn same_installation(self, other: Self) -> bool {
        self.id == other.id
    }

    pub fn request(&mut self, action: ModulatorAction) {
        let revision = next_id();
        self.control.revision = revision;
        match action {
            ModulatorAction::Restart { release } => {
                self.control.restart = revision;
                self.control.released = release;
            }
            ModulatorAction::Release => self.control.released = true,
        }
    }

    pub fn control_since(self, previous: Option<Self>) -> Option<ModulatorAction> {
        let previous = previous
            .filter(|value| self.same_installation(*value))
            .map(|value| value.control)
            .unwrap_or_default();
        if self.control.revision == previous.revision {
            return None;
        }
        Some(if self.control.restart != previous.restart {
            ModulatorAction::Restart {
                release: self.control.released,
            }
        } else {
            ModulatorAction::Release
        })
    }

    pub fn handle(self, owner: ModulatorOwner, slot: usize) -> ModulatorHandle {
        ModulatorHandle {
            id: self.id,
            owner,
            slot,
        }
    }
}

pub fn invalid_handle() -> AudioError {
    AudioError::InvalidParameter {
        name: "modulator handle",
        reason: "unknown, stale or belongs to a different owner",
    }
}

pub fn validate_slot(slot: usize) -> Result<(), AudioError> {
    if slot < MAX_MODULATORS {
        Ok(())
    } else {
        Err(AudioError::InvalidParameter {
            name: "modulator slot",
            reason: "must be in 0..8",
        })
    }
}

pub trait ModulatorHandleInternal: Sized {
    fn resolve(self, value: Option<ModulatorSlot>) -> Result<Modulator, AudioError>;
}

impl ModulatorHandleInternal for ModulatorHandle {
    fn resolve(self, value: Option<ModulatorSlot>) -> Result<Modulator, AudioError> {
        value
            .filter(|value| value.id == self.id)
            .map(|value| value.definition)
            .ok_or_else(invalid_handle)
    }
}

pub trait ModulatorActionInternal: Sized {
    fn validate(self, definition: Modulator) -> Result<(), AudioError>;
}

impl ModulatorActionInternal for ModulatorAction {
    fn validate(self, definition: Modulator) -> Result<(), AudioError> {
        if matches!(self, Self::Release | Self::Restart { release: true })
            && !matches!(definition.source, super::ModulatorSource::Ahdsr { .. })
        {
            return Err(AudioError::InvalidParameter {
                name: "modulator release",
                reason: "requires an AHDSR envelope",
            });
        }
        Ok(())
    }
}
