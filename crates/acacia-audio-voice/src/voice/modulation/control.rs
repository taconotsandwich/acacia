use super::{AudioModulator, MAX_MODULATORS};
use acacia_audio_core::{AudioBusId, AudioError, AudioEventId, AudioVoiceId};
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

/// What an installed modulator belongs to; [`AudioModulation::owner_id`] is
/// that voice's, event's or bus's id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AudioModulatorOwner {
    Voice,
    Event,
    Bus,
}

/// An installed modulator. Replacement, removal, target effect retirement, preset application or owner
/// retirement invalidates it, even when a replacement has the same definition.
/// Event handles survive stop/start while the instance retains its slots.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AudioModulation {
    id: u64,
    owner: AudioModulatorOwner,
    owner_id: u32,
    slot: usize,
}

impl AudioModulation {
    /// The kind of thing the modulator is installed on.
    pub fn owner(&self) -> AudioModulatorOwner {
        self.owner
    }

    /// The id of the voice, event or bus the modulator is installed on.
    pub fn owner_id(&self) -> u32 {
        self.owner_id
    }

    /// The modulator slot of its owner.
    pub fn slot(&self) -> usize {
        self.slot
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ModulatorSlot {
    id: u64,
    pub definition: AudioModulator,
    control: ControlRequest,
}

impl ModulatorSlot {
    pub fn new(definition: AudioModulator) -> Self {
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

    pub fn handle(self, owner: AudioModulatorOwner, owner_id: u32, slot: usize) -> AudioModulation {
        AudioModulation {
            id: self.id,
            owner,
            owner_id,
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
    /// The handle an interop caller describes by its parts.
    fn from_parts(id: u64, owner: AudioModulatorOwner, owner_id: u32, slot: usize) -> Self;
    /// The identity of the installation, which a replacement in the same slot
    /// does not share.
    fn id(self) -> u64;
    /// The voice the modulator is installed on, when a voice owns it.
    fn voice(self) -> Option<AudioVoiceId>;
    /// The event the modulator is installed on, when an event owns it.
    fn event(self) -> Option<AudioEventId>;
    /// The bus the modulator is installed on, when a bus owns it.
    fn bus(self) -> Option<AudioBusId>;
    fn resolve(self, value: Option<ModulatorSlot>) -> Result<AudioModulator, AudioError>;
}

impl ModulatorHandleInternal for AudioModulation {
    fn from_parts(id: u64, owner: AudioModulatorOwner, owner_id: u32, slot: usize) -> Self {
        Self {
            id,
            owner,
            owner_id,
            slot,
        }
    }

    fn id(self) -> u64 {
        self.id
    }

    fn voice(self) -> Option<AudioVoiceId> {
        (self.owner == AudioModulatorOwner::Voice).then_some(AudioVoiceId(self.owner_id))
    }

    fn event(self) -> Option<AudioEventId> {
        (self.owner == AudioModulatorOwner::Event).then_some(AudioEventId(self.owner_id))
    }

    fn bus(self) -> Option<AudioBusId> {
        (self.owner == AudioModulatorOwner::Bus).then_some(AudioBusId(self.owner_id))
    }

    fn resolve(self, value: Option<ModulatorSlot>) -> Result<AudioModulator, AudioError> {
        value
            .filter(|value| value.id == self.id)
            .map(|value| value.definition)
            .ok_or_else(invalid_handle)
    }
}

pub trait ModulatorActionInternal: Sized {
    fn validate(self, definition: AudioModulator) -> Result<(), AudioError>;
}

impl ModulatorActionInternal for ModulatorAction {
    fn validate(self, definition: AudioModulator) -> Result<(), AudioError> {
        if matches!(self, Self::Release | Self::Restart { release: true })
            && !matches!(definition, AudioModulator::Ahdsr { .. })
        {
            return Err(AudioError::InvalidParameter {
                name: "modulator release",
                reason: "requires an AHDSR envelope",
            });
        }
        Ok(())
    }
}
