//! Reference objects, the managed `[Reference]` fields: an object reached more than once is
//! written in full the first time, with `$id` and `$type`, and as `{"$ref": id}` after. A
//! read builds each object once and shares it, so shared objects and cycles survive the
//! trip; a `$ref` that comes before the object's first occurrence reads that occurrence
//! first, wherever it sits in the tree. A data asset holds a tree, so it shares nothing and
//! names an implementation with `type`, by its full or its short name.

use crate::codec::{TreeObject, simple_name};
use crate::error::TreeError;
use crate::reader::{DATA_TYPE_KEY, LoadMode, TreeReader};
use crate::text::kind;
use crate::values::to_i64;
use crate::writer::{ID_KEY, REF_KEY, TYPE_KEY, TreeWriter};
use acacia_binary::{Table, Value};
use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::collections::btree_map::Entry;
use alloc::format;
use alloc::vec::Vec;
use core::any::Any;

/// One implementation of a reference contract, by the names a stored object may give it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Implementation {
    /// The canonical name, which `$type` holds.
    pub name: &'static str,
    /// The short name a data asset's `type` may give instead.
    pub simple_name: &'static str,
    /// Old canonical names an older build wrote.
    pub former_names: &'static [&'static str],
}

impl Implementation {
    /// The names of the object type `T`.
    pub const fn of<T: TreeObject>() -> Self {
        Self {
            name: T::NAME,
            simple_name: T::SIMPLE_NAME,
            former_names: T::FORMER_NAMES,
        }
    }
}

/// A reference contract, the managed interface or base class a `[Reference]` field names:
/// an enum with one variant per implementation, each holding a [`TreeObject`]. A field
/// holds it as [`crate::Shared`].
pub trait TreeReference: Sized + 'static {
    /// The contract's canonical name, which errors name.
    const CONTRACT: &'static str;
    /// Each implementation, in variant order.
    const IMPLEMENTATIONS: &'static [Implementation];

    /// The index in [`TreeReference::IMPLEMENTATIONS`] of this value's implementation.
    fn implementation(&self) -> usize;

    /// A default value of the implementation at `index`.
    fn create(index: usize) -> Self;

    /// The implementation's fields, as its [`TreeObject::write_fields`] writes them.
    fn write_fields(&mut self, writer: &mut TreeWriter) -> Result<Table, TreeError>;

    /// Reads the implementation's fields, as its [`TreeObject::read_fields`] does.
    fn read_fields<'a>(
        &mut self,
        reader: &mut TreeReader<'a>,
        table: &'a Table,
        reserved: usize,
    ) -> Result<(), TreeError>;
}

/// What [`TreeReader::try_resolve`] found in a reference table.
pub(crate) enum Resolution<S> {
    /// An object read before, or `None` where a Lenient read finds nothing it can share.
    Resolved(Option<S>),
    /// A first occurrence, to read now.
    Read,
}

/// One object a read built, with the table it was read from.
#[derive(Debug)]
struct Registered<'a> {
    value: Box<dyn Any>,
    type_name: &'static str,
    source: &'a Table,
}

/// The reference objects one read has built, by `$id` and in the order it built them, and,
/// once a `$ref` comes before its object, every table in the tree that holds an `$id`.
#[derive(Debug)]
pub(crate) struct ReferenceGraph<'a> {
    root: &'a Table,
    objects: BTreeMap<i64, Registered<'a>>,
    order: Vec<i64>,
    sites: Option<BTreeMap<i64, &'a Table>>,
}

impl<'a> ReferenceGraph<'a> {
    pub(crate) fn new(root: &'a Table) -> Self {
        Self {
            root,
            objects: BTreeMap::new(),
            order: Vec::new(),
            sites: None,
        }
    }

    /// How many objects the read has built.
    pub(crate) fn count(&self) -> usize {
        self.order.len()
    }

    /// Forgets the objects built after the first `count`, which a failed read built.
    pub(crate) fn rollback(&mut self, count: usize) {
        for id in self.order.drain(count.min(self.order.len())..) {
            self.objects.remove(&id);
        }
    }

    /// The table anywhere in the tree whose `$id` is `id`. Two tables with one `$id` fail.
    fn site(&mut self, id: i64) -> Result<Option<&'a Table>, TreeError> {
        if self.sites.is_none() {
            let mut sites = BTreeMap::new();
            collect(self.root, &mut sites)?;
            self.sites = Some(sites);
        }
        Ok(self
            .sites
            .as_ref()
            .and_then(|sites| sites.get(&id).copied()))
    }
}

fn collect<'a>(table: &'a Table, sites: &mut BTreeMap<i64, &'a Table>) -> Result<(), TreeError> {
    if let Some(Value::Integer(id)) = table.get(ID_KEY)
        && sites.insert(*id, table).is_some()
    {
        return Err(TreeError::new(format!("'$id' {id} appears twice.")));
    }
    table
        .values()
        .try_for_each(|value| collect_value(value, sites))
}

fn collect_value<'a>(
    value: &'a Value,
    sites: &mut BTreeMap<i64, &'a Table>,
) -> Result<(), TreeError> {
    match value {
        Value::Table(table) => collect(table, sites),
        Value::Array(items) => items.iter().try_for_each(|item| collect_value(item, sites)),
        _ => Ok(()),
    }
}

impl<'a> TreeReader<'a> {
    /// The object a reference table names: a `$ref` to an object read before, or the table
    /// an object was read from met again. A `$ref` to an object not read yet points `table`
    /// at its first occurrence, to read now. A `$ref` that names nothing fails a Strict read
    /// and gives `None` in a Lenient one.
    pub(crate) fn try_resolve<S: Clone + 'static>(
        &mut self,
        table: &mut &'a Table,
        contract: &str,
    ) -> Result<Resolution<S>, TreeError> {
        if self.is_data_asset() {
            return require_tree(table).map(|()| Resolution::Read);
        }
        let mode = self.mode();
        let Some(stored) = table.get(REF_KEY) else {
            if let Some(Value::Integer(own)) = table.get(ID_KEY)
                && let Some(registered) = self.graph.objects.get(own)
                && core::ptr::eq(registered.source, *table)
            {
                return resolved(mode, registered, ID_KEY, *own, contract);
            }
            return Ok(Resolution::Read);
        };
        if table.len() != 1 {
            return Err(TreeError::new("A '$ref' table holds no other keys."));
        }
        let id = to_i64(stored)?;
        if let Some(registered) = self.graph.objects.get(&id) {
            return resolved(mode, registered, REF_KEY, id, contract);
        }
        if let Some(site) = self.graph.site(id)? {
            *table = site;
            return Ok(Resolution::Read);
        }
        match mode {
            LoadMode::Lenient => Ok(Resolution::Resolved(None)),
            LoadMode::Strict => Err(TreeError::new(format!(
                "'$ref' {id} names no object in the tree."
            ))),
        }
    }

    /// The name of the implementation a first occurrence gives in `$type`. A data asset
    /// gives it in `type`, as a full name or a short one, which maps to the canonical name;
    /// a name that matches none comes back as it is.
    pub(crate) fn reference_type(
        &self,
        table: &'a Table,
        implementations: &'static [Implementation],
    ) -> Result<&'a str, TreeError> {
        if !self.is_data_asset() {
            return match table.get(TYPE_KEY) {
                Some(Value::String(name)) => Ok(name),
                Some(other) => Err(TreeError::new(format!(
                    "'$type' expects a string, found {}.",
                    kind(other)
                ))),
                None => Err(TreeError::new("A [Reference] object needs a '$type' key.")),
            };
        }
        let name = match table.get(DATA_TYPE_KEY) {
            Some(Value::String(name)) => name.as_str(),
            Some(other) => {
                return Err(TreeError::at_path(
                    DATA_TYPE_KEY,
                    format!("Expected a string, found {}.", kind(other)),
                ));
            }
            None => {
                return Err(TreeError::new(format!(
                    "A [Reference] object needs a '{DATA_TYPE_KEY}' key."
                )));
            }
        };
        Ok(implementations
            .iter()
            .find(|implementation| {
                implementation.simple_name == name || implementation.name == name
            })
            .or_else(|| {
                implementations.iter().find(|implementation| {
                    implementation
                        .former_names
                        .iter()
                        .any(|former| simple_name(former) == name)
                })
            })
            .map_or(name, |implementation| implementation.name))
    }

    /// Records a first occurrence under its `$id` before its fields are read, so a cycle back
    /// to it resolves. Gives how many reserved keys the table holds: `$type`, and `$id`.
    pub(crate) fn register<S: 'static>(
        &mut self,
        table: &'a Table,
        value: S,
        type_name: &'static str,
    ) -> Result<usize, TreeError> {
        let Some(stored) = table.get(ID_KEY) else {
            return Ok(1);
        };
        let id = to_i64(stored)?;
        if id <= 0 {
            return Err(TreeError::new(format!(
                "'$id' must be positive, found {id}."
            )));
        }
        match self.graph.objects.entry(id) {
            Entry::Occupied(_) => Err(TreeError::new(format!("'$id' {id} appears twice."))),
            Entry::Vacant(slot) => {
                self.graph.order.push(id);
                slot.insert(Registered {
                    value: Box::new(value),
                    type_name,
                    source: table,
                });
                Ok(2)
            }
        }
    }

    /// A first occurrence whose type is no implementation of `contract`: `None` in a
    /// Lenient read.
    pub(crate) fn unknown_type<S>(
        &self,
        type_name: &str,
        contract: &str,
    ) -> Result<Option<S>, TreeError> {
        if self.mode() == LoadMode::Lenient {
            return Ok(None);
        }
        let detail =
            format!("'{type_name}' is not a known [Reference] implementation of '{contract}'.");
        Err(if self.is_data_asset() {
            TreeError::at_path(DATA_TYPE_KEY, detail)
        } else {
            TreeError::new(detail)
        })
    }
}

fn resolved<S: Clone + 'static>(
    mode: LoadMode,
    registered: &Registered<'_>,
    key: &str,
    id: i64,
    contract: &str,
) -> Result<Resolution<S>, TreeError> {
    match registered.value.downcast_ref::<S>() {
        Some(found) => Ok(Resolution::Resolved(Some(found.clone()))),
        None if mode == LoadMode::Lenient => Ok(Resolution::Resolved(None)),
        None => Err(TreeError::new(format!(
            "'{key}' {id} names a '{}', which is not a '{contract}'.",
            registered.type_name
        ))),
    }
}

/// A data asset holds a tree: a table that shares an object fails.
fn require_tree(table: &Table) -> Result<(), TreeError> {
    let key = if table.contains_key(REF_KEY) {
        REF_KEY
    } else if table.contains_key(ID_KEY) {
        ID_KEY
    } else {
        return Ok(());
    };
    Err(TreeError::new(format!(
        "'{key}' shares an object, but a data asset holds a tree: make the object its own asset and refer to it with AssetRef<T>."
    )))
}

/// The implementation a stored name gives, with its canonical name: the one whose canonical
/// name it is, else the first that once had that name.
pub(crate) fn implementation_of(
    implementations: &'static [Implementation],
    name: &str,
) -> Option<(usize, &'static str)> {
    implementations
        .iter()
        .position(|implementation| implementation.name == name)
        .or_else(|| {
            implementations
                .iter()
                .position(|implementation| implementation.former_names.contains(&name))
        })
        .and_then(|index| {
            implementations
                .get(index)
                .map(|implementation| (index, implementation.name))
        })
}

#[cfg(test)]
mod tests {
    use super::{Implementation, Resolution, implementation_of};
    use crate::codec::simple_name;
    use crate::reader::{LoadMode, TreeReader};
    use acacia_binary::{Table, Value};
    use alloc::string::String;

    const IMPLEMENTATIONS: &[Implementation] = &[
        Implementation {
            name: "Game.Dash",
            simple_name: "Dash",
            former_names: &["Old.Blink", "Game.Chain"],
        },
        Implementation {
            name: "Game.Chain",
            simple_name: "Chain",
            former_names: &["Old.Blink", "Old.Link"],
        },
    ];

    fn single(key: &str, value: Value) -> Table {
        Table::from([(String::from(key), value)])
    }

    fn name(value: &str) -> Value {
        Value::String(String::from(value))
    }

    #[test]
    fn simple_names_are_the_last_segment() {
        assert_eq!(simple_name("Game.Items.Weapon"), "Weapon");
        assert_eq!(simple_name("Weapon"), "Weapon");
        assert_eq!(simple_name("game::Weapon"), "game::Weapon");
    }

    #[test]
    fn canonical_names_win_over_former_names_and_the_first_former_wins() {
        assert_eq!(
            implementation_of(IMPLEMENTATIONS, "Game.Chain"),
            Some((1, "Game.Chain"))
        );
        assert_eq!(
            implementation_of(IMPLEMENTATIONS, "Old.Blink"),
            Some((0, "Game.Dash"))
        );
        assert_eq!(
            implementation_of(IMPLEMENTATIONS, "Old.Link"),
            Some((1, "Game.Chain"))
        );
        assert_eq!(implementation_of(IMPLEMENTATIONS, "Dash"), None);
    }

    #[test]
    fn a_data_asset_names_an_implementation_by_full_or_short_name() {
        let tables = ["Chain", "Game.Dash", "Link", "Blink", "Nope"]
            .map(|value| single("type", name(value)));
        let (missing, number) = (Table::new(), single("type", Value::Integer(1)));
        let root = Table::new();
        let reader = TreeReader::new(LoadMode::Strict, &root, true);
        let names: alloc::vec::Vec<&str> = tables
            .iter()
            .map(|table| {
                reader
                    .reference_type(table, IMPLEMENTATIONS)
                    .expect("named")
            })
            .collect();
        assert_eq!(
            names,
            ["Game.Chain", "Game.Dash", "Game.Chain", "Game.Dash", "Nope"]
        );
        let error = reader
            .reference_type(&missing, IMPLEMENTATIONS)
            .expect_err("missing");
        assert_eq!(
            error.to_string(),
            "A [Reference] object needs a 'type' key."
        );
        let error = reader
            .reference_type(&number, IMPLEMENTATIONS)
            .expect_err("number");
        assert_eq!(
            error.to_string(),
            "type: Expected a string, found an integer."
        );
        let error = reader
            .unknown_type::<u8>("Nope", "Game.IAbility")
            .expect_err("unknown");
        assert_eq!(
            error.to_string(),
            "type: 'Nope' is not a known [Reference] implementation of 'Game.IAbility'."
        );
    }

    #[test]
    fn a_data_asset_holds_a_tree_and_shares_nothing() {
        let shared = [("$ref", Value::Integer(1)), ("$id", Value::Integer(1))]
            .map(|(key, value)| single(key, value));
        let plain = single("type", name("Dash"));
        let root = Table::new();
        let mut reader = TreeReader::new(LoadMode::Lenient, &root, true);
        for (table, key) in shared.iter().zip(["$ref", "$id"]) {
            let mut at = table;
            let Err(error) = reader.try_resolve::<u8>(&mut at, "Game.IAbility") else {
                panic!("{key} shares an object");
            };
            assert_eq!(
                error.to_string(),
                alloc::format!(
                    "'{key}' shares an object, but a data asset holds a tree: make the object its own asset and refer to it with AssetRef<T>."
                )
            );
        }
        let mut at = &plain;
        assert!(matches!(
            reader.try_resolve::<u8>(&mut at, "Game.IAbility"),
            Ok(Resolution::Read)
        ));
    }
}
