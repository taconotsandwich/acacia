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
use crate::reader::{DATA_TYPE_KEY, LoadMode, TreeReader};
use acacia_binary::{Table, Value};
use alloc::string::String;

/// Hooks around a write and a read. Both do nothing unless the type overrides them.
pub trait SerializationCallbacks {
    /// Runs before the fields are written, so it may change what they hold.
    fn on_before_save(&mut self) {}

    /// Runs after the fields are read and any upgrade has run.
    fn on_after_load(&mut self) {}
}

/// A type whose stored data changed shape: it reads a tree written at an older version, or
/// with keys this build no longer has.
pub trait Upgradable {
    /// Runs after the known fields are read, at every version, with the version the tree
    /// was written at and every key it holds. The keys no field read are dropped after.
    fn upgrade(&mut self, from_version: i32, stored: &mut StoredFields<'_, '_>);
}

/// The stored table of one value an upgrade brings up to date: every key the tree holds,
/// known or not, except the reserved ones (`$version`, `$id`, `$type`, and a data asset's
/// reference `type`).
pub struct StoredFields<'r, 'a> {
    table: &'a Table,
    reader: &'r mut TreeReader<'a>,
    reference: bool,
}

impl<'a> StoredFields<'_, 'a> {
    /// The stored keys, in the order the tree holds them.
    pub fn names(&self) -> impl Iterator<Item = &'a str> + '_ {
        self.table
            .keys()
            .map(String::as_str)
            .filter(|name| !self.is_reserved(name))
    }

    /// The value stored under `name`, read by the rules a Strict read of a `T` field uses;
    /// `None` when the key is missing, reserved, or its value does not read as a `T`. A
    /// reference object, stored in full or as a `$ref`, reads as the one object the rest of
    /// the tree shares.
    pub fn try_get<T: TreeCodec>(&mut self, name: &str) -> Option<T> {
        if self.is_reserved(name) {
            return None;
        }
        let value = self.table.get(name)?;
        self.reader.read_stored(value).ok()
    }

    fn is_reserved(&self, name: &str) -> bool {
        name.starts_with('$')
            || (self.reference && self.reader.is_data_asset() && name == DATA_TYPE_KEY)
    }
}

impl<'a> TreeReader<'a> {
    /// Runs the upgrade of `value`, whose known fields are read, with every key of `table`.
    /// `reference` marks a reference object, whose reference keys are left out.
    pub fn upgrade<T: Upgradable>(
        &mut self,
        value: &mut T,
        from_version: i32,
        table: &'a Table,
        reference: bool,
    ) {
        let mut stored = StoredFields {
            table,
            reader: self,
            reference,
        };
        value.upgrade(from_version, &mut stored);
    }

    /// Reads `value` Strict for [`StoredFields::try_get`], sharing this read's reference
    /// objects. A read that fails forgets the objects it registered.
    fn read_stored<T: TreeCodec>(&mut self, value: &'a Value) -> Result<T, TreeError> {
        let mode = core::mem::replace(&mut self.mode, LoadMode::Strict);
        let registered = self.graph.count();
        let read = T::read_new(self, value);
        self.mode = mode;
        if read.is_err() {
            self.graph.rollback(registered);
        }
        read
    }
}

#[cfg(test)]
mod tests {
    use super::StoredFields;
    use crate::reader::{LoadMode, TreeReader};
    use acacia_binary::{Table, Value};
    use alloc::string::String;
    use alloc::vec::Vec;

    fn stored() -> Table {
        [
            ("$id", Value::Integer(1)),
            ("$version", Value::Integer(2)),
            ("rank", Value::Integer(4)),
            ("type", Value::String(String::from("Dash"))),
        ]
        .into_iter()
        .map(|(key, value)| (String::from(key), value))
        .collect()
    }

    fn names(table: &Table, data_asset: bool, reference: bool) -> Vec<String> {
        let mut reader = TreeReader::new(LoadMode::Strict, table, data_asset);
        let mut fields = StoredFields {
            table,
            reader: &mut reader,
            reference,
        };
        let names = fields.names().map(String::from).collect();
        assert_eq!(fields.try_get::<i64>("$version"), None);
        assert_eq!(fields.try_get::<i64>("rank"), Some(4));
        names
    }

    #[test]
    fn a_data_asset_reference_leaves_out_its_type_key() {
        let table = stored();
        assert_eq!(names(&table, true, true), ["rank"]);
        assert_eq!(names(&table, true, false), ["rank", "type"]);
        assert_eq!(names(&table, false, true), ["rank", "type"]);
    }

    #[test]
    fn a_stored_read_is_strict_and_the_mode_comes_back() {
        let table = stored();
        let mut reader = TreeReader::new(LoadMode::Lenient, &table, true);
        let mut fields = StoredFields {
            table: &table,
            reader: &mut reader,
            reference: true,
        };
        assert_eq!(fields.try_get::<String>("type"), None);
        assert_eq!(fields.try_get::<String>("rank"), None);
        assert_eq!(reader.mode(), LoadMode::Lenient);
    }
}
