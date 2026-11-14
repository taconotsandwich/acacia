//! The state of one value-tree read, and the rules every generated read applies: a missing
//! key keeps the field, a key an older build wrote under a former name still reads, a value
//! that breaks a rule fails the read (Strict) or keeps the field (Lenient), and an unknown
//! key fails a Strict read.

use crate::codec::TreeCodec;
use crate::error::TreeError;
use crate::references::ReferenceGraph;
use crate::text::kind;
use crate::writer::{ID_KEY, TYPE_KEY, VERSION_KEY};
use acacia_binary::{Table, Value};
use alloc::format;
use alloc::string::{String, ToString};

/// How a read treats a value that breaks a rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadMode {
    /// Any broken value fails the whole read, with its path.
    Strict,
    /// A broken value keeps the field's current value; unknown keys are ignored.
    Lenient,
}

/// The data-asset type key: a data asset names a reference implementation with `type`.
pub const DATA_TYPE_KEY: &str = "type";

/// One read over the tree rooted at `root`, with the reference objects read so far.
#[derive(Debug)]
pub struct TreeReader<'a> {
    pub(crate) mode: LoadMode,
    data_asset: bool,
    #[cfg_attr(not(feature = "std"), allow(dead_code))]
    pub(crate) graph: ReferenceGraph<'a>,
}

impl<'a> TreeReader<'a> {
    pub(crate) fn new(mode: LoadMode, root: &'a Table, data_asset: bool) -> Self {
        Self {
            mode,
            data_asset,
            graph: ReferenceGraph::new(root),
        }
    }

    pub fn mode(&self) -> LoadMode {
        self.mode
    }

    /// Whether this read is a data asset's, which holds a tree and names reference
    /// implementations with `type`.
    pub fn is_data_asset(&self) -> bool {
        self.data_asset
    }

    /// The version `table` was written at: 1 when it has no `$version`. A version that is
    /// not a positive integer, or newer than `current`, fails a Strict read; a Lenient read
    /// gets `None` and leaves the object as it is.
    pub fn version(&self, table: &Table, current: i32) -> Result<Option<i32>, TreeError> {
        let Some(stored) = table.get(VERSION_KEY) else {
            return Ok(Some(1));
        };
        let problem = match stored {
            Value::Integer(number) if *number >= 1 => {
                if *number > i64::from(current) {
                    format!(
                        "version {number} is newer than {current}, the newest this build reads."
                    )
                } else {
                    return Ok(Some(i32::try_from(*number).unwrap_or(current)));
                }
            }
            other => format!("Expected a positive integer, found {}.", kind(other)),
        };
        match self.mode {
            LoadMode::Lenient => Ok(None),
            LoadMode::Strict => Err(TreeError::at_path(VERSION_KEY, problem)),
        }
    }

    /// Reads the field stored under `key`, or else under the first of its former names
    /// present, into `value`, counting the key in `found`. A missing key keeps `value`.
    pub fn field<T: TreeCodec>(
        &mut self,
        table: &'a Table,
        found: &mut usize,
        key: &str,
        former: &[&str],
        value: &mut T,
    ) -> Result<(), TreeError> {
        let Some(stored) = lookup(table, key, former) else {
            return Ok(());
        };
        *found += 1;
        match value.read_into(self, stored) {
            Ok(()) => Ok(()),
            Err(error) => self.field_error(error, key),
        }
    }

    /// [`TreeReader::field`] for an upgradable type: a name that is not a member of the
    /// field's enum leaves the field as it is, for the upgrade to map.
    pub fn upgradable_field<T: TreeCodec>(
        &mut self,
        table: &'a Table,
        found: &mut usize,
        key: &str,
        former: &[&str],
        value: &mut T,
    ) -> Result<(), TreeError> {
        let Some(stored) = lookup(table, key, former) else {
            return Ok(());
        };
        *found += 1;
        match value.read_into(self, stored) {
            Ok(()) => Ok(()),
            Err(error) if error.is_unknown_enum_name() => Ok(()),
            Err(error) => self.field_error(error, key),
        }
    }

    /// A field that failed to read: the read fails (Strict) or the field keeps its value.
    pub fn field_error(&self, error: TreeError, name: &str) -> Result<(), TreeError> {
        match self.mode {
            LoadMode::Strict => Err(error.at(name, true)),
            LoadMode::Lenient => Ok(()),
        }
    }

    /// An array, set or dictionary element that failed to read; the collection fails with
    /// the element's path (Strict) or as is (Lenient, where its field keeps its value).
    pub fn element_error(&self, error: TreeError, segment: &str) -> TreeError {
        match self.mode {
            LoadMode::Strict => error.at(segment, false),
            LoadMode::Lenient => error,
        }
    }

    /// Fails a Strict read of `table` on the first key no field read: `found` keys matched
    /// `known` (field names and former names). `$version` always passes, and so do the
    /// reference keys of a reference object.
    pub fn end_table(
        &self,
        table: &Table,
        found: usize,
        known: &[&str],
        reference: bool,
    ) -> Result<(), TreeError> {
        if found == table.len() || self.mode == LoadMode::Lenient {
            return Ok(());
        }
        for key in table.keys() {
            let key = key.as_str();
            if known.contains(&key) || key == VERSION_KEY {
                continue;
            }
            if reference
                && (if self.data_asset {
                    key == DATA_TYPE_KEY
                } else {
                    key == ID_KEY || key == TYPE_KEY
                })
            {
                continue;
            }
            return Err(TreeError::at_path(key, "unknown key."));
        }
        Ok(())
    }
}

/// The value stored under `key`, or else under the first former name present.
pub fn lookup<'a>(table: &'a Table, key: &str, former: &[&str]) -> Option<&'a Value> {
    table
        .get(key)
        .or_else(|| former.iter().find_map(|name| table.get(*name)))
}

pub fn table_of(value: &Value) -> Result<&Table, TreeError> {
    match value {
        Value::Table(table) => Ok(table),
        other => Err(TreeError::new(format!(
            "Expected a table, found {}.",
            kind(other)
        ))),
    }
}

pub fn array_of(value: &Value) -> Result<&[Value], TreeError> {
    match value {
        Value::Array(items) => Ok(items),
        other => Err(TreeError::new(format!(
            "Expected an array, found {}.",
            kind(other)
        ))),
    }
}

/// A set element or dictionary key that equals an earlier one.
pub fn duplicate(segment: &str) -> TreeError {
    TreeError::new(format!("{segment} appears twice."))
}

/// A stored text dictionary key, the inverse of [`crate::writer::key_of`].
pub fn string_key(key: &str) -> Result<String, TreeError> {
    if !key.starts_with('$') {
        return Ok(key.to_string());
    }
    match key.strip_prefix('$') {
        Some(rest) if rest.starts_with('$') => Ok(rest.to_string()),
        _ => Err(TreeError::new(format!(
            "Dictionary key '{key}' starts with a single '$', which is reserved."
        ))),
    }
}

/// A stored integer dictionary key, which must be in canonical decimal form.
pub fn integer_key(key: &str) -> Result<i64, TreeError> {
    match key.parse::<i64>() {
        Ok(number) if number.to_string() == key => Ok(number),
        _ => Err(TreeError::new(format!(
            "Dictionary key '{key}' is not an integer in canonical decimal form."
        ))),
    }
}

/// A stored unsigned 64-bit dictionary key, which must be in canonical decimal form.
pub fn uint64_key(key: &str) -> Result<u64, TreeError> {
    match key.parse::<u64>() {
        Ok(number) if number.to_string() == key => Ok(number),
        _ => Err(TreeError::new(format!(
            "Dictionary key '{key}' is not an unsigned integer in canonical decimal form."
        ))),
    }
}

/// An integer key narrowed to a smaller type, which fails like a checked managed cast.
pub fn narrow_key<T: TryFrom<i64>>(key: &str) -> Result<T, TreeError> {
    T::try_from(integer_key(key)?)
        .map_err(|_| TreeError::new("Arithmetic operation resulted in an overflow."))
}

#[cfg(test)]
mod tests {
    use super::{LoadMode, TreeReader, integer_key, string_key, uint64_key};
    use acacia_binary::{Table, Value};
    use alloc::string::String;

    fn table(entries: &[(&str, Value)]) -> Table {
        entries
            .iter()
            .map(|(key, value)| (String::from(*key), value.clone()))
            .collect()
    }

    #[test]
    fn versions_default_to_one_and_reject_newer_or_bad() {
        let root = Table::new();
        let strict = TreeReader::new(LoadMode::Strict, &root, false);
        assert_eq!(strict.version(&Table::new(), 2), Ok(Some(1)));
        assert_eq!(
            strict.version(&table(&[("$version", Value::Integer(2))]), 2),
            Ok(Some(2))
        );
        let newer = strict
            .version(&table(&[("$version", Value::Integer(3))]), 2)
            .expect_err("newer");
        assert_eq!(
            newer.to_string(),
            "$version: version 3 is newer than 2, the newest this build reads."
        );
        let bad = strict
            .version(&table(&[("$version", Value::Integer(0))]), 2)
            .expect_err("zero");
        assert_eq!(
            bad.to_string(),
            "$version: Expected a positive integer, found an integer."
        );
        let lenient = TreeReader::new(LoadMode::Lenient, &root, false);
        assert_eq!(
            lenient.version(&table(&[("$version", Value::Boolean(true))]), 2),
            Ok(None)
        );
    }

    #[test]
    fn unknown_keys_fail_only_strict_reads() {
        let root = Table::new();
        let stored = table(&[
            ("$id", Value::Integer(1)),
            ("$type", Value::String(String::from("T"))),
            ("bogus", Value::Integer(1)),
            ("name", Value::Integer(1)),
        ]);
        let strict = TreeReader::new(LoadMode::Strict, &root, false);
        let error = strict
            .end_table(&stored, 3, &["name"], true)
            .expect_err("bogus");
        assert_eq!(error.to_string(), "bogus: unknown key.");
        assert!(strict.end_table(&stored, 4, &["name"], true).is_ok());
        let lenient = TreeReader::new(LoadMode::Lenient, &root, false);
        assert!(lenient.end_table(&stored, 1, &["name"], false).is_ok());
    }

    #[test]
    fn dictionary_keys_round_their_rules() {
        assert_eq!(string_key("$$gold").as_deref(), Ok("$gold"));
        assert_eq!(
            string_key("$gold").expect_err("lone").detail(),
            "Dictionary key '$gold' starts with a single '$', which is reserved."
        );
        assert_eq!(integer_key("-1"), Ok(-1));
        assert_eq!(
            integer_key("+2").expect_err("sign").detail(),
            "Dictionary key '+2' is not an integer in canonical decimal form."
        );
        assert!(integer_key("02").is_err());
        assert_eq!(uint64_key("18446744073709551615"), Ok(u64::MAX));
        assert!(uint64_key("+1").is_err());
    }
}
