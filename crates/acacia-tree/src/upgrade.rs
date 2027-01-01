//! The hooks a type adds to its codec, as the managed `ISerializationCallbacks` and
//! `IUpgradable`: one runs before the fields are written, one brings an older tree up to date
//! with every key it stored, and one runs after the fields are read.
//!
//! A generated read runs them in the managed order: the version check, the known fields, the
//! upgrade, then the after-load hook. An upgradable type keeps the keys it does not know for
//! the upgrade, so its Strict read does not reject them, and a stored enum name that is no
//! longer a member leaves the field as it was, for the upgrade to map.

use crate::codec::TreeCodec;
use crate::error::TreeError;
use crate::reader::{LoadMode, TreeReader};
use acacia_binary::{Table, Value};
use alloc::string::String;

/// Hooks around a write and a read. Both do nothing unless the type overrides them. An error
/// from one fails the write or the read, at the path of the value the hook ran on.
pub trait SerializationCallbacks {
    /// Runs before the fields are written, so it may change what they hold.
    fn on_before_save(&mut self) -> Result<(), TreeError> {
        Ok(())
    }

    /// Runs after the fields are read and any upgrade has run.
    fn on_after_load(&mut self) -> Result<(), TreeError> {
        Ok(())
    }
}

/// A type whose stored data changed shape: it reads a tree written at an older version, or
/// with keys this build no longer has.
pub trait Upgradable {
    /// Runs after the known fields are read, at every version, with the version the tree
    /// was written at and every key it holds. The keys no field read are dropped after. An
    /// error fails the read, at the path of this value.
    fn upgrade(&mut self, from_version: i32, stored: &mut StoredFields<'_, '_>) -> Result<(), TreeError>;
}

/// The stored table of one value an upgrade brings up to date: every key the tree holds,
/// known or not, except the reserved ones, which start with `$`.
pub struct StoredFields<'r, 'a> {
    table: &'a Table,
    reader: &'r mut TreeReader,
}

impl<'a> StoredFields<'_, 'a> {
    /// The stored keys, in the order the tree holds them.
    pub fn names(&self) -> impl Iterator<Item = &'a str> + '_ {
        self.table.keys().map(String::as_str).filter(|name| !is_reserved(name))
    }

    /// The value stored under `name`, read by the rules a Strict read of a `T` field uses;
    /// `None` when the key is missing, reserved, or its value does not read as a `T`.
    pub fn try_get<T: TreeCodec>(&mut self, name: &str) -> Option<T> {
        if is_reserved(name) {
            return None;
        }
        let value = self.table.get(name)?;
        self.reader.read_stored(value).ok()
    }
}

fn is_reserved(name: &str) -> bool {
    name.starts_with('$')
}

impl TreeReader {
    /// Runs the upgrade of `value`, whose known fields are read, with every key of `table`.
    pub fn upgrade<T: Upgradable>(&mut self, value: &mut T, from_version: i32, table: &Table) -> Result<(), TreeError> {
        let mut stored = StoredFields { table, reader: self };
        value.upgrade(from_version, &mut stored)
    }

    /// Reads `value` Strict for [`StoredFields::try_get`].
    fn read_stored<T: TreeCodec>(&mut self, value: &Value) -> Result<T, TreeError> {
        let mode = core::mem::replace(&mut self.mode, LoadMode::Strict);
        let read = T::read_new(self, value);
        self.mode = mode;
        read
    }
}

#[cfg(test)]
#[path = "tests/upgrade.rs"]
mod tests;
