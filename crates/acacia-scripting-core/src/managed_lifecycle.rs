use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};

use acacia_ecs::{LogicalAccessKey, Resource};

use crate::script_host::{CallbackMask, ScriptTypeId};

static NEXT_LIFECYCLE_REVISION: AtomicU64 = AtomicU64::new(1);

pub const MANAGED_SCRIPT_STATE_DOMAIN: u64 = 0x4143_4143_4941_4d53;

fn next_lifecycle_revision() -> u64 {
    loop {
        let revision = NEXT_LIFECYCLE_REVISION.fetch_add(1, Ordering::Relaxed);
        if revision != 0 {
            return revision;
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum ManagedLifecycleAccessMode {
    WorldExclusive = 0,
    Declared = 1,
}

impl TryFrom<u8> for ManagedLifecycleAccessMode {
    type Error = ManagedLifecycleRegistryError;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::WorldExclusive),
            1 => Ok(Self::Declared),
            _ => Err(ManagedLifecycleRegistryError::InvalidAccessMode(value)),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ManagedLifecycleDescriptor {
    access_mode: ManagedLifecycleAccessMode,
    reads: Vec<LogicalAccessKey>,
    writes: Vec<LogicalAccessKey>,
}

impl ManagedLifecycleDescriptor {
    pub fn world_exclusive() -> Self {
        Self {
            access_mode: ManagedLifecycleAccessMode::WorldExclusive,
            reads: Vec::new(),
            writes: Vec::new(),
        }
    }

    pub fn declared(
        reads: Vec<LogicalAccessKey>,
        writes: Vec<LogicalAccessKey>,
    ) -> Result<Self, ManagedLifecycleRegistryError> {
        let read_set = reads.iter().copied().collect::<HashSet<_>>();
        let write_set = writes.iter().copied().collect::<HashSet<_>>();
        if read_set.len() != reads.len() || write_set.len() != writes.len() {
            return Err(ManagedLifecycleRegistryError::DuplicateAccessKey);
        }
        if read_set.iter().any(|key| write_set.contains(key)) {
            return Err(ManagedLifecycleRegistryError::ConflictingAccessKey);
        }
        Ok(Self {
            access_mode: ManagedLifecycleAccessMode::Declared,
            reads,
            writes,
        })
    }

    pub const fn access_mode(&self) -> ManagedLifecycleAccessMode {
        self.access_mode
    }

    pub fn reads(&self) -> &[LogicalAccessKey] {
        &self.reads
    }

    pub fn writes(&self) -> &[LogicalAccessKey] {
        &self.writes
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ManagedLifecycleRegistryError {
    InvalidCallbackBit(u32),
    InvalidAccessMode(u8),
    DuplicateAccessKey,
    ConflictingAccessKey,
}

pub struct ManagedLifecycleRegistry {
    active: HashMap<(ScriptTypeId, u32), ManagedLifecycleDescriptor>,
    staged: Option<HashMap<(ScriptTypeId, u32), ManagedLifecycleDescriptor>>,
    revision: u64,
}

impl ManagedLifecycleRegistry {
    pub fn new() -> Self {
        Self {
            active: HashMap::new(),
            staged: None,
            revision: next_lifecycle_revision(),
        }
    }

    pub fn begin_registration_set(&mut self) {
        self.staged = Some(HashMap::new());
    }

    pub fn registration_set_active(&self) -> bool {
        self.staged.is_some()
    }

    pub fn abort_registration_set(&mut self) {
        self.staged = None;
    }

    pub fn commit_registration_set(&mut self) {
        let Some(staged) = self.staged.take() else {
            return;
        };
        self.active = staged;
        self.revision = next_lifecycle_revision();
    }

    pub fn register(
        &mut self,
        script_type_id: ScriptTypeId,
        callback_bit: u32,
        descriptor: ManagedLifecycleDescriptor,
    ) -> Result<(), ManagedLifecycleRegistryError> {
        validate_callback_bit(callback_bit)?;
        let target = self.staged.as_mut().unwrap_or(&mut self.active);
        target.insert((script_type_id, callback_bit), descriptor);
        if self.staged.is_none() {
            self.revision = next_lifecycle_revision();
        }
        Ok(())
    }

    /// Drop the staged descriptors of a type the commit refuses to register, so
    /// the active registry never describes a script the world cannot dispatch.
    pub fn quarantine_staged_type(&mut self, script_type_id: ScriptTypeId) {
        let Some(staged) = self.staged.as_mut() else {
            return;
        };
        staged.retain(|(staged_id, _), _| *staged_id != script_type_id);
    }

    pub fn descriptor(&self, script_type_id: ScriptTypeId, callback_bit: u32) -> Option<&ManagedLifecycleDescriptor> {
        self.active.get(&(script_type_id, callback_bit))
    }

    pub fn descriptor_or_fallback(
        &self,
        script_type_id: ScriptTypeId,
        callback_bit: u32,
    ) -> ManagedLifecycleDescriptor {
        self.descriptor(script_type_id, callback_bit)
            .cloned()
            .unwrap_or_else(ManagedLifecycleDescriptor::world_exclusive)
    }

    pub const fn revision(&self) -> u64 {
        self.revision
    }

    pub fn clear(&mut self) {
        self.active.clear();
        self.staged = None;
        self.revision = next_lifecycle_revision();
    }
}

impl Default for ManagedLifecycleRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl Resource for ManagedLifecycleRegistry {}

fn validate_callback_bit(callback_bit: u32) -> Result<(), ManagedLifecycleRegistryError> {
    if matches!(
        callback_bit,
        CallbackMask::CB_AWAKE
            | CallbackMask::CB_START
            | CallbackMask::CB_UPDATE
            | CallbackMask::CB_FIXED
            | CallbackMask::CB_LATE
            | CallbackMask::CB_ON_ENABLE
            | CallbackMask::CB_ON_DISABLE
            | CallbackMask::CB_DESTROY
            | CallbackMask::CB_APPLICATION_QUIT
            | CallbackMask::CB_APPLICATION_FOCUS_GAINED
            | CallbackMask::CB_APPLICATION_FOCUS_LOST
            | CallbackMask::CB_APPLICATION_SUSPENDED
            | CallbackMask::CB_APPLICATION_RESUMED
            | CallbackMask::CB_LOW_MEMORY
    ) {
        Ok(())
    } else {
        Err(ManagedLifecycleRegistryError::InvalidCallbackBit(callback_bit))
    }
}

#[cfg(test)]
#[path = "tests/managed_lifecycle/mod.rs"]
mod tests;
