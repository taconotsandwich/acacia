//! Set and map script fields.
//!
//! A set is authored as an array of its elements, a map as an array of
//! `{ Key, Value }` rows: the shapes C# authors a `HashSet` and a `Dictionary`
//! in. A repeated element or key reads once, and a repeated key keeps the last
//! row's value, as the C# collection does. Each element, key and value reads by
//! its own type's strict rule, so a bad one reports its row: `items[2].Key`.
//!
//! A set or map renders its elements in set order (integers, then strings by
//! their UTF-8 bytes; elements that rank equal keep the collection's own
//! order), so a hash collection renders the same rows on every run.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use acacia_binary::{Table, Value};
use acacia_tree::{sort_set, sort_set_by};

use super::{AuthoredFieldError, AuthoredScriptFields, FieldElement, FieldValue};
use crate::registry::records::{FieldContainer, FieldKind, FieldMeta};

/// The row member that holds a map entry's key.
pub const DICTIONARY_KEY: &str = "Key";
/// The row member that holds a map entry's value.
pub const DICTIONARY_VALUE: &str = "Value";

/// The `Key` or `Value` member a map field lists, typed by `T`.
const fn row_member<T: FieldValue>(name: &'static str) -> FieldMeta {
    FieldMeta {
        replication: acacia_scripting_core::ReplicationPolicy::NONE,
        name,
        asset_type: T::ASSET_TYPE,
        kind: T::KIND,
        container: T::CONTAINER,
        attributes: &[],
        former_names: &[],
        children: T::CHILDREN,
        variants: T::VARIANTS,
    }
}

impl<T: FieldElement + Ord> FieldValue for BTreeSet<T> {
    const KIND: FieldKind = T::KIND;
    const ASSET_TYPE: Option<&'static str> = T::ASSET_TYPE;
    const CONTAINER: FieldContainer = FieldContainer::Set;
    const CHILDREN: &'static [FieldMeta] = T::CHILDREN;
    const VARIANTS: &'static [&'static str] = T::VARIANTS;

    fn read_authored(
        fields: &AuthoredScriptFields,
        key: &str,
    ) -> Result<Option<Self>, AuthoredFieldError> {
        read_set(fields, key)
    }

    fn to_authored(&self) -> Value {
        set_to_authored(self.iter())
    }
}

impl<K: FieldElement + Ord, V: FieldElement> FieldValue for BTreeMap<K, V> {
    const KIND: FieldKind = FieldKind::Table;
    const CONTAINER: FieldContainer = FieldContainer::Dictionary;
    const CHILDREN: &'static [FieldMeta] = &[
        row_member::<K>(DICTIONARY_KEY),
        row_member::<V>(DICTIONARY_VALUE),
    ];

    fn read_authored(
        fields: &AuthoredScriptFields,
        key: &str,
    ) -> Result<Option<Self>, AuthoredFieldError> {
        read_map(fields, key)
    }

    fn to_authored(&self) -> Value {
        map_to_authored(self.iter())
    }
}

#[cfg(feature = "std")]
mod hashed {
    use core::hash::{BuildHasher, Hash};
    use std::collections::{HashMap, HashSet};

    use acacia_binary::Value;

    use super::{
        AuthoredFieldError, AuthoredScriptFields, DICTIONARY_KEY, DICTIONARY_VALUE, FieldContainer,
        FieldElement, FieldKind, FieldMeta, FieldValue, map_to_authored, read_map, read_set,
        row_member, set_to_authored,
    };

    impl<T: FieldElement + Hash + Eq, S: BuildHasher + Default> FieldValue for HashSet<T, S> {
        const KIND: FieldKind = T::KIND;
        const ASSET_TYPE: Option<&'static str> = T::ASSET_TYPE;
        const CONTAINER: FieldContainer = FieldContainer::Set;
        const CHILDREN: &'static [FieldMeta] = T::CHILDREN;
        const VARIANTS: &'static [&'static str] = T::VARIANTS;

        fn read_authored(
            fields: &AuthoredScriptFields,
            key: &str,
        ) -> Result<Option<Self>, AuthoredFieldError> {
            read_set(fields, key)
        }

        fn to_authored(&self) -> Value {
            set_to_authored(self.iter())
        }
    }

    impl<K, V, S> FieldValue for HashMap<K, V, S>
    where
        K: FieldElement + Hash + Eq,
        V: FieldElement,
        S: BuildHasher + Default,
    {
        const KIND: FieldKind = FieldKind::Table;
        const CONTAINER: FieldContainer = FieldContainer::Dictionary;
        const CHILDREN: &'static [FieldMeta] = &[
            row_member::<K>(DICTIONARY_KEY),
            row_member::<V>(DICTIONARY_VALUE),
        ];

        fn read_authored(
            fields: &AuthoredScriptFields,
            key: &str,
        ) -> Result<Option<Self>, AuthoredFieldError> {
            read_map(fields, key)
        }

        fn to_authored(&self) -> Value {
            map_to_authored(self.iter())
        }
    }
}

/// The set authored for `key`: its element array, read as a list and gathered.
fn read_set<T: FieldElement, C: FromIterator<T>>(
    fields: &AuthoredScriptFields,
    key: &str,
) -> Result<Option<C>, AuthoredFieldError> {
    Ok(T::read_authored_list(fields, key)?.map(|items| items.into_iter().collect()))
}

/// The map authored for `key`: one entry per `{ Key, Value }` row, a later row
/// replacing an earlier one with an equal key.
fn read_map<K: FieldElement, V: FieldElement, M: Default + Extend<(K, V)>>(
    fields: &AuthoredScriptFields,
    key: &str,
) -> Result<Option<M>, AuthoredFieldError> {
    let rows = match fields.value(key) {
        None => return Ok(None),
        Some(Value::Array(rows)) => rows,
        Some(other) => {
            return Err(row_mismatch(
                String::from(key),
                format!(
                    "expected an array of {{ Key, Value }} rows, found {}",
                    shape(other)
                ),
            ));
        }
    };
    let mut map = M::default();
    for (index, row) in rows.iter().enumerate() {
        map.extend(core::iter::once(read_row(row, &format!("{key}[{index}]"))?));
    }
    Ok(Some(map))
}

/// One `{ Key, Value }` row: a table of exactly those two members.
fn read_row<K: FieldElement, V: FieldElement>(
    row: &Value,
    slot: &str,
) -> Result<(K, V), AuthoredFieldError> {
    let Value::Table(table) = row else {
        return Err(row_mismatch(
            String::from(slot),
            format!("expected a {{ Key, Value }} table, found {}", shape(row)),
        ));
    };
    if table.len() != 2
        || !table.contains_key(DICTIONARY_KEY)
        || !table.contains_key(DICTIONARY_VALUE)
    {
        let members = table.keys().map(String::as_str).collect::<Vec<_>>();
        return Err(row_mismatch(
            String::from(slot),
            format!("expected exactly the members Key and Value, found {members:?}"),
        ));
    }
    let members = AuthoredScriptFields::from_table(table.clone());
    let key = K::read_authored(&members, DICTIONARY_KEY).map_err(|error| error.within(slot))?;
    let value = V::read_authored(&members, DICTIONARY_VALUE).map_err(|error| error.within(slot))?;
    key.zip(value).ok_or_else(|| {
        row_mismatch(
            String::from(slot),
            String::from("a row member read as unauthored"),
        )
    })
}

fn row_mismatch(field: String, detail: String) -> AuthoredFieldError {
    AuthoredFieldError::TypeMismatch {
        field,
        expected: "dictionary",
        detail,
    }
}

/// The authored shape a mismatch names.
fn shape(value: &Value) -> &'static str {
    match value {
        Value::String(_) => "a string",
        Value::Integer(_) => "an integer",
        Value::Float(_) => "a float",
        Value::Boolean(_) => "a boolean",
        Value::Datetime(_) => "a datetime",
        Value::Array(_) => "an array",
        Value::Table(_) => "a table",
    }
}

/// A set's authored form: its elements in set order.
fn set_to_authored<'a, T: FieldElement + 'a>(items: impl Iterator<Item = &'a T>) -> Value {
    let mut items = items.map(T::to_authored).collect::<Vec<_>>();
    sort_set(&mut items);
    Value::Array(items)
}

/// A map's authored form: its `{ Key, Value }` rows in the set order of their
/// keys.
fn map_to_authored<'a, K: FieldElement + 'a, V: FieldElement + 'a>(
    entries: impl Iterator<Item = (&'a K, &'a V)>,
) -> Value {
    let mut rows = entries
        .map(|(key, value)| (key.to_authored(), value.to_authored()))
        .collect::<Vec<_>>();
    sort_set_by(&mut rows, |row| &row.0);
    Value::Array(
        rows.into_iter()
            .map(|(key, value)| {
                let mut row = Table::new();
                row.insert(String::from(DICTIONARY_KEY), key);
                row.insert(String::from(DICTIONARY_VALUE), value);
                Value::Table(row)
            })
            .collect(),
    )
}
