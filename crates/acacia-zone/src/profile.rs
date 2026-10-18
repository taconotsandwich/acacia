use std::any::{Any, TypeId};
use std::fmt;

use acacia_core::{Asset, Resource};

use crate::registry::ZoneOverride;

struct Entry {
    type_id: TypeId,
    type_name: &'static str,
    value: Box<dyn Any + Send + Sync>,
}

/// The overrides one zone applies: at most one value per override type.
#[derive(Default)]
pub struct ZoneProfile {
    entries: Vec<Entry>,
}

impl Resource for ZoneProfile {}

impl Asset for ZoneProfile {
    const TYPE_NAME: &'static str = "acacia.zone.zoneprofile";
}

impl ZoneProfile {
    pub fn new() -> Self {
        Self::default()
    }

    /// The profile with `value` added, replacing any value of the same type.
    pub fn with<T: ZoneOverride>(mut self, value: T) -> Self {
        self.insert(value);
        self
    }

    /// Add `value`, replacing any value of the same type.
    pub fn insert<T: ZoneOverride>(&mut self, value: T) {
        let type_id = TypeId::of::<T>();
        let value: Box<dyn Any + Send + Sync> = Box::new(value);
        match self
            .entries
            .iter_mut()
            .find(|entry| entry.type_id == type_id)
        {
            Some(entry) => entry.value = value,
            None => self.entries.push(Entry {
                type_id,
                type_name: T::TYPE_NAME,
                value,
            }),
        }
    }

    /// The override of type `T`, if the profile has one.
    pub fn get<T: ZoneOverride>(&self) -> Option<&T> {
        let type_id = TypeId::of::<T>();
        self.entries
            .iter()
            .find(|entry| entry.type_id == type_id)
            .and_then(|entry| entry.value.downcast_ref())
    }

    /// The type names of the overrides in the profile, in insertion order.
    pub fn type_names(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.entries.iter().map(|entry| entry.type_name)
    }
}

impl fmt::Debug for ZoneProfile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ZoneProfile")
            .field("overrides", &self.type_names().collect::<Vec<_>>())
            .finish()
    }
}
