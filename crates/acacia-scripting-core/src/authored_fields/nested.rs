//! Nested fields: the authored table of a `#[serializable]` struct field, and
//! the element tables of a list of them.
//!
//! A struct field `stats` with a member `hp` is authored either as a nested
//! table (`stats = { hp = 3 }`) or as a literal dotted key (`"stats.hp" = 3`),
//! the two spellings the managed authored layer accepts for the canonical leaf
//! `stats.hp`. A view merges both into one child table; one leaf spelled both
//! ways is an error, as it is there. Former names apply per leaf: a member
//! missing under the current key reads from the first former key that holds
//! it.

use alloc::borrow::ToOwned;
use alloc::format;
use alloc::vec::Vec;
use core::ops::Bound;

use acacia_binary::{Table, Value};

use super::values::{Slot, kind_of, mismatch};
use super::{AuthoredFieldError, AuthoredScriptFields};

impl AuthoredFieldError {
    /// This error as reported from inside the field `parent`: member `hp` of
    /// `stats` reads `stats.hp`, and of the element `items[2]` reads
    /// `items[2].hp`.
    pub fn within(self, parent: &str) -> Self {
        match self {
            Self::TypeMismatch {
                field,
                expected,
                detail,
            } => Self::TypeMismatch {
                field: format!("{parent}.{field}"),
                expected,
                detail,
            },
            other => other,
        }
    }
}

impl AuthoredScriptFields {
    /// A view over an already decoded field table.
    pub fn from_table(fields: Table) -> Self {
        Self { fields }
    }

    /// The value authored under exactly `key`, or `None`.
    pub fn value(&self, key: &str) -> Option<&Value> {
        self.fields.get(key)
    }

    /// The entries authored as literal dotted keys under `key`: `key.hp`,
    /// `key.inner.x`, with the `key.` prefix still on.
    pub(super) fn dotted<'s>(&'s self, key: &str) -> impl Iterator<Item = (&'s str, &'s Value)> {
        let prefix = format!("{key}.");
        self.fields
            .range::<str, _>((Bound::Included(prefix.as_str()), Bound::Unbounded))
            .map(|(stored, value)| (stored.as_str(), value))
            .take_while(move |(stored, _)| stored.starts_with(&prefix))
    }

    /// The authored table of the struct field `key`, or `None` when none of its
    /// members was authored. The members stored under `key` win; one missing
    /// there reads from the first of `former_keys` that holds it. `expected`
    /// names the struct type in a mismatch.
    pub fn nested(
        &self,
        key: &str,
        former_keys: &[&str],
        expected: &'static str,
    ) -> Result<Option<Self>, AuthoredFieldError> {
        let mut merged: Option<Table> = None;
        for stored in core::iter::once(key).chain(former_keys.iter().copied()) {
            let Some(members) = self.members(stored, expected)? else {
                continue;
            };
            let merged = merged.get_or_insert_with(Table::new);
            for (name, value) in members {
                merged.entry(name).or_insert(value);
            }
        }
        Ok(merged.map(Self::from_table))
    }

    /// The members authored under the one key `stored`, from the nested table
    /// and the literal dotted keys together.
    fn members(
        &self,
        stored: &str,
        expected: &'static str,
    ) -> Result<Option<Table>, AuthoredFieldError> {
        let mut members = match self.fields.get(stored) {
            None => None,
            Some(Value::Table(table)) => Some(table.clone()),
            Some(other) => {
                return Err(mismatch(
                    Slot::Field(stored),
                    expected,
                    format!("expected a table, found {}", kind_of(other)),
                ));
            }
        };
        for (path, value) in self.dotted(stored) {
            let member = &path[stored.len() + 1..];
            let members = members.get_or_insert_with(Table::new);
            if members.contains_key(member) {
                return Err(mismatch(
                    Slot::Field(path),
                    expected,
                    "appears in both literal and dotted-table form".to_owned(),
                ));
            }
            members.insert(member.to_owned(), value.clone());
        }
        Ok(members)
    }

    /// The element tables of the list-of-structs field `key`, or `None` when it
    /// was not authored. A list is read whole from one key, the first of `key`
    /// and `former_keys` that was authored. `expected` names the list type in a
    /// mismatch.
    pub fn nested_list(
        &self,
        key: &str,
        former_keys: &[&str],
        expected: &'static str,
    ) -> Result<Option<Vec<Self>>, AuthoredFieldError> {
        let stored = self.stored_key(key, former_keys);
        let items = match self.fields.get(stored) {
            None => return Ok(None),
            Some(Value::Array(items)) => items,
            Some(other) => {
                return Err(mismatch(
                    Slot::Field(stored),
                    expected,
                    format!("expected an array of tables, found {}", kind_of(other)),
                ));
            }
        };
        items
            .iter()
            .enumerate()
            .map(|(index, item)| match item {
                Value::Table(table) => Ok(Self::from_table(table.clone())),
                other => Err(mismatch(
                    Slot::Element(stored, index),
                    expected,
                    format!("expected a table, found {}", kind_of(other)),
                )),
            })
            .collect::<Result<Vec<_>, _>>()
            .map(Some)
    }
}
