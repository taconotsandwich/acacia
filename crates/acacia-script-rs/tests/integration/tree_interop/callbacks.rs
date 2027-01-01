use crate::support::tree_fixture;
use acacia_script_rs::script::serializable;
use acacia_tree::{LoadMode, SerializationCallbacks, Table, TreeError, Value};

/// The managed `TreeTally` struct, whose callbacks change the value it writes and reads.
/// The derive finds the hooks through the `SerializationCallbacks` impl alone.
#[serializable(name = "Acacia.Engine.Tests.TreeTally")]
#[derive(Debug, Default)]
struct TreeTally {
    count: i32,
    #[non_serialized]
    loaded: bool,
}

impl SerializationCallbacks for TreeTally {
    fn on_before_save(&mut self) -> Result<(), TreeError> {
        self.count = self.count.max(1);
        Ok(())
    }

    fn on_after_load(&mut self) -> Result<(), TreeError> {
        self.loaded = true;
        Ok(())
    }
}

/// The managed `TreeInventory`, which stores its items as one packed string.
#[serializable(name = "Acacia.Engine.Tests.TreeInventory")]
#[derive(Debug, Default)]
struct TreeInventory {
    packed: String,
    tally: TreeTally,
    #[non_serialized]
    items: Vec<String>,
    #[non_serialized]
    calls: Vec<String>,
}

impl SerializationCallbacks for TreeInventory {
    fn on_before_save(&mut self) -> Result<(), TreeError> {
        self.packed = self.items.join(",");
        self.calls.push(String::from("save"));
        Ok(())
    }

    fn on_after_load(&mut self) -> Result<(), TreeError> {
        self.calls.push(format!("load {} {}", self.packed, self.tally.count));
        self.items = self.packed.split(',').map(String::from).collect();
        Ok(())
    }
}

/// The managed `TreeQuiet`, whose callbacks are the default ones, which do nothing.
#[serializable(name = "Acacia.Engine.Tests.TreeQuiet")]
#[derive(Debug, PartialEq)]
struct TreeQuiet {
    value: i32,
}

impl Default for TreeQuiet {
    fn default() -> Self {
        Self { value: 1 }
    }
}

impl SerializationCallbacks for TreeQuiet {}

fn text(value: &str) -> Value {
    Value::String(String::from(value))
}

fn tally(count: i64) -> Value {
    Value::Table(Table::from([(String::from("count"), Value::Integer(count))]))
}

fn inventory(items: &[&str]) -> TreeInventory {
    TreeInventory {
        items: items.iter().copied().map(String::from).collect(),
        ..TreeInventory::default()
    }
}

#[test]
fn callbacks_write_and_read_the_csharp_fixture() {
    let expected = tree_fixture("callbacks.aval");
    let mut source = inventory(&["sword", "shield"]);
    assert_eq!(acacia_tree::write(&mut source).expect("writes"), expected);

    let copy: TreeInventory = acacia_tree::read(&expected, LoadMode::Strict).expect("reads");
    assert_eq!(copy.items, ["sword", "shield"]);
    assert!(copy.tally.loaded);
}

#[test]
fn before_save_runs_before_the_fields_are_written() {
    let mut source = inventory(&["rope", "lamp"]);
    let table = acacia_tree::write_table(&mut source).expect("writes");
    assert_eq!(
        table,
        Table::from([
            (String::from("packed"), text("rope,lamp")),
            (String::from("tally"), tally(1)),
        ])
    );
    assert_eq!(source.calls, ["save"]);
}

#[test]
fn after_load_runs_after_the_fields_are_filled() {
    let stored = Table::from([
        (String::from("packed"), text("map,key")),
        (String::from("tally"), tally(4)),
    ]);
    let mut read = TreeInventory::default();
    acacia_tree::read_table_into(&stored, &mut read, LoadMode::Strict).expect("reads");
    assert_eq!(read.calls, ["load map,key 4"]);
    assert_eq!(read.items, ["map", "key"]);
    assert!(read.tally.loaded);
}

#[test]
fn a_struct_root_sees_its_own_callbacks() {
    let bytes = acacia_tree::write(&mut TreeTally::default()).expect("writes");
    let tally: TreeTally = acacia_tree::read(&bytes, LoadMode::Strict).expect("reads");
    assert_eq!((tally.count, tally.loaded), (1, true));
}

#[test]
fn the_default_callbacks_do_nothing() {
    let bytes = acacia_tree::write(&mut TreeQuiet { value: 5 }).expect("writes");
    let quiet: TreeQuiet = acacia_tree::read(&bytes, LoadMode::Strict).expect("reads");
    assert_eq!(quiet, TreeQuiet { value: 5 });
}

/// A type whose hooks refuse what they are told to.
#[serializable]
#[derive(Debug, Default)]
struct Guarded {
    level: i32,
    #[non_serialized]
    refuses_save: bool,
}

impl SerializationCallbacks for Guarded {
    fn on_before_save(&mut self) -> Result<(), TreeError> {
        match self.refuses_save {
            true => Err(TreeError::new("not ready to save.")),
            false => Ok(()),
        }
    }

    fn on_after_load(&mut self) -> Result<(), TreeError> {
        match self.level {
            0.. => Ok(()),
            level => Err(TreeError::new(format!("level {level} is negative."))),
        }
    }
}

#[serializable]
#[derive(Debug, Default)]
struct Guard {
    watched: Guarded,
}

#[test]
fn a_hook_that_fails_fails_the_write_or_the_read_at_its_value() {
    let mut refusing = Guard::default();
    refusing.watched.refuses_save = true;
    let error = acacia_tree::write(&mut refusing).expect_err("the before-save hook refuses");
    assert_eq!((error.path(), error.detail()), ("watched", "not ready to save."));

    let mut negative = Guard::default();
    negative.watched.level = -2;
    let bytes = acacia_tree::write(&mut negative).expect("writes");
    let error = acacia_tree::read::<Guard>(&bytes, LoadMode::Strict).expect_err("the after-load hook refuses");
    assert_eq!((error.path(), error.detail()), ("watched", "level -2 is negative."));
}
