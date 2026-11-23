use crate::event::globals::GlobalParameter;
use crate::event::runtime::AudioEvents;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::memory::MemoryReservation;
use acacia_audio_core::memory::table::Table;
use acacia_audio_core::{AudioError, AudioMemoryCategory};
use acacia_audio_device::event::parameter_value::{ParameterValue, invalid};
use acacia_audio_mixer::event::AudioEventId;
use acacia_audio_mixer::event::parameter::ParameterFlags;
use serde::{Deserialize, Serialize};

/// Live owners allowed until `set_audio_owner_budget` says otherwise.
pub const DEFAULT_AUDIO_OWNER_BUDGET: usize = 1024;

/// A game object registered with `AudioEvents`. Ids are never reissued, so a
/// released id stays stale for good. Zero means unowned and is never issued.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AudioOwnerId(pub u64);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioOwnerParameterInspection {
    pub name: String,
    pub value: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioOwnerInspection {
    pub id: AudioOwnerId,
    pub parameters: Vec<AudioOwnerParameterInspection>,
}

struct OwnerValue {
    value: ParameterValue,
    _storage: MemoryReservation,
}

#[derive(Default)]
struct OwnerRow {
    values: Table<String, OwnerValue>,
}

pub(in crate::event) struct OwnerTable {
    rows: Table<AudioOwnerId, OwnerRow>,
    next: u64,
    budget: usize,
    last_sample: Option<u64>,
}

impl Default for OwnerTable {
    fn default() -> Self {
        Self {
            rows: Table::default(),
            next: 1,
            budget: DEFAULT_AUDIO_OWNER_BUDGET,
            last_sample: None,
        }
    }
}

impl AudioEvents {
    /// Fails once the budget is reached. Release an owner to make room.
    pub fn register_audio_owner(&mut self) -> Result<AudioOwnerId, AudioError> {
        if self.syncs.owners.rows.len() >= self.syncs.owners.budget {
            return Err(invalid("audio owner budget exhausted"));
        }
        let growth = self.syncs.owners.rows.prepare_growth(1, &self.memory)?;
        let id = AudioOwnerId(self.syncs.owners.next);
        self.syncs.owners.next += 1;
        self.syncs.owners.rows.commit_growth(growth);
        self.syncs
            .owners
            .rows
            .insert_reserved(id, OwnerRow::default());
        Ok(id)
    }

    /// Instances bound to a released owner keep playing and read the global
    /// fallback. The id is never issued again.
    pub fn release_audio_owner(&mut self, owner: AudioOwnerId) -> Result<(), AudioError> {
        self.syncs
            .owners
            .rows
            .remove(&owner)
            .map(drop)
            .ok_or_else(unknown_owner)
    }

    pub fn audio_owner_live(&self, owner: AudioOwnerId) -> bool {
        self.syncs.owners.rows.contains_key(&owner)
    }

    pub fn audio_owners(&self) -> impl Iterator<Item = AudioOwnerId> + '_ {
        self.syncs.owners.rows.keys().copied()
    }

    pub fn audio_owner_budget(&self) -> usize {
        self.syncs.owners.budget
    }

    /// Fails when `budget` is below the current number of live owners.
    pub fn set_audio_owner_budget(&mut self, budget: usize) -> Result<(), AudioError> {
        if budget < self.syncs.owners.rows.len() {
            return Err(invalid("audio owner budget is below the live owner count"));
        }
        self.syncs.owners.budget = budget;
        Ok(())
    }

    /// Binds an instance to a live owner. The owner also scopes concurrency, so
    /// the rules of `set_concurrency_owner` apply.
    pub fn set_audio_owner(
        &mut self,
        id: AudioEventId,
        owner: AudioOwnerId,
    ) -> Result<(), AudioError> {
        if !self.audio_owner_live(owner) {
            return Err(unknown_owner());
        }
        self.set_concurrency_owner(id, owner.0)
    }

    pub fn set_owner_parameter(
        &mut self,
        owner: AudioOwnerId,
        name: &str,
        value: f32,
    ) -> Result<(), AudioError> {
        let (definition, mut next) = self.owner_write(owner, name)?;
        next.set(&definition.definition, value)?;
        self.store_owner_value(owner, name, next)
    }

    /// The value `owner` hears: its own row, else the global fallback.
    pub fn owner_parameter(&self, owner: AudioOwnerId, name: &str) -> Option<f32> {
        let global = owner_global(self.globals.get(name))?;
        let value = self
            .syncs
            .owners
            .rows
            .get(&owner)
            .and_then(|row| row.values.get(name))
            .map_or(&global.value, |entry| &entry.value);
        Some(value.read(&global.definition.kind))
    }

    /// Drops this owner's value, so it follows the global fallback again.
    pub fn clear_owner_parameter(
        &mut self,
        owner: AudioOwnerId,
        name: &str,
    ) -> Result<(), AudioError> {
        self.syncs
            .owners
            .rows
            .get_mut(&owner)
            .ok_or_else(unknown_owner)?
            .values
            .remove(name);
        Ok(())
    }

    pub fn set_owner_parameter_velocity(
        &mut self,
        owner: AudioOwnerId,
        name: &str,
        units_per_second: f32,
    ) -> Result<(), AudioError> {
        super::validate_velocity(units_per_second)?;
        let (global, mut next) = self.owner_write(owner, name)?;
        if !global.definition.flags.contains(ParameterFlags::VELOCITY)
            || global.definition.flags.contains(ParameterFlags::READ_ONLY)
        {
            return Err(invalid("parameter velocity is not writable"));
        }
        next.velocity = units_per_second;
        self.store_owner_value(owner, name, next)
    }

    /// An instance writes through its owner, and an unowned instance writes the
    /// fallback. A stale owner fails instead of writing the fallback, because
    /// every other object would hear it.
    pub(in crate::event) fn set_instance_owner_parameter(
        &mut self,
        owner: u64,
        name: &str,
        value: f32,
    ) -> Result<(), AudioError> {
        if owner == 0 {
            self.set_global_parameter(name, value)
        } else {
            self.set_owner_parameter(AudioOwnerId(owner), name, value)
        }
    }

    pub(super) fn set_instance_owner_velocity(
        &mut self,
        owner: u64,
        name: &str,
        units_per_second: f32,
    ) -> Result<(), AudioError> {
        if owner == 0 {
            self.set_global_parameter_velocity(name, units_per_second)
        } else {
            self.set_owner_parameter_velocity(AudioOwnerId(owner), name, units_per_second)
        }
    }

    /// Advances owner values by clock time, so ramps do not depend on block size.
    pub(in crate::event) fn advance_owner_parameters(&mut self) {
        let (sample, rate) = {
            let concurrency = self.concurrency.lock();
            (
                concurrency.clock.current_samples(),
                f64::from(concurrency.clock.sample_rate()),
            )
        };
        let seconds = self
            .syncs
            .owners
            .last_sample
            .map_or(0.0, |last| sample.saturating_sub(last) as f64 / rate);
        self.syncs.owners.last_sample = Some(sample);
        for row in self.syncs.owners.rows.values_mut() {
            for entry in row.values.values_mut() {
                entry.value.advance(seconds as f32);
            }
        }
    }

    /// Each live owner with the values it overrides.
    pub fn audio_owner_inspection(&self) -> Vec<AudioOwnerInspection> {
        self.syncs
            .owners
            .rows
            .iter()
            .map(|(id, row)| AudioOwnerInspection {
                id: *id,
                parameters: row
                    .values
                    .iter()
                    .filter_map(|(name, entry)| {
                        let global = self.globals.get(name)?;
                        Some(AudioOwnerParameterInspection {
                            name: name.clone(),
                            value: entry.value.read(&global.definition.kind),
                        })
                    })
                    .collect(),
            })
            .collect()
    }

    fn owner_write(
        &self,
        owner: AudioOwnerId,
        name: &str,
    ) -> Result<(&GlobalParameter, ParameterValue), AudioError> {
        let global = owner_global(self.globals.get(name))
            .ok_or_else(|| invalid("unknown owner parameter"))?;
        let row = self
            .syncs
            .owners
            .rows
            .get(&owner)
            .ok_or_else(unknown_owner)?;
        // A velocity parameter ramps from what this object was already hearing.
        let current = row
            .values
            .get(name)
            .map_or(&global.value, |entry| &entry.value);
        Ok((global, current.clone()))
    }

    fn store_owner_value(
        &mut self,
        owner: AudioOwnerId,
        name: &str,
        value: ParameterValue,
    ) -> Result<(), AudioError> {
        let row = self
            .syncs
            .owners
            .rows
            .get_mut(&owner)
            .ok_or_else(unknown_owner)?;
        if let Some(entry) = row.values.get_mut(name) {
            entry.value = value;
            return Ok(());
        }
        let growth = row.values.prepare_growth(1, &self.memory)?;
        let storage = self
            .memory
            .reserve(AudioMemoryCategory::Dsp, name.len() as u64)?;
        row.values.commit_growth(growth);
        row.values.insert_reserved(
            name.to_owned(),
            OwnerValue {
                value,
                _storage: storage,
            },
        );
        Ok(())
    }
}

fn owner_global(global: Option<&GlobalParameter>) -> Option<&GlobalParameter> {
    global.filter(|global| global.definition.flags.contains(ParameterFlags::OWNER))
}

fn unknown_owner() -> AudioError {
    invalid("unknown or released audio owner")
}
