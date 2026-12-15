//! `#[via_serde]` fields: the managed `TreeCollections` again, with its nested objects
//! declared as serde types instead of `#[serializable]` ones. The bridge applies the
//! managed read rules on top of serde, so the tree is the C# fixture byte for byte.

use super::types::TreeDamage;
use crate::support::tree_fixture;
use acacia_script_rs::serializable;
use acacia_script_rs::acacia_tree::{self, LoadMode, Table, Value};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
enum SerdeDamage {
    #[default]
    Blunt,
    Fire,
    Ice,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct SerdeAction {
    damage_type: SerdeDamage,
    name: String,
    power: i32,
}

impl Default for SerdeAction {
    fn default() -> Self {
        Self {
            damage_type: SerdeDamage::Blunt,
            name: String::new(),
            power: 5,
        }
    }
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct SerdeStats {
    health: i32,
    speed: f32,
}

#[serializable(name = "Acacia.Engine.Tests.TreeCollections")]
#[derive(Debug, Default, PartialEq)]
struct BridgedCollections {
    names: Vec<Option<String>>,
    tags: HashSet<String>,
    numbers: BTreeSet<i32>,
    damages: HashSet<TreeDamage>,
    costs: HashMap<String, i32>,
    resist: HashMap<TreeDamage, f32>,
    slots: BTreeMap<i32, String>,
    flags: BTreeMap<u64, bool>,
    #[via_serde]
    actions: Vec<SerdeAction>,
    #[via_serde]
    optional: Vec<Option<SerdeAction>>,
    #[via_serde]
    stats: HashMap<String, SerdeStats>,
    maybes: Vec<Option<i32>>,
    scores: Vec<i32>,
}

fn text(value: &str) -> String {
    String::from(value)
}

/// The value the managed fixture test writes.
fn sample() -> BridgedCollections {
    BridgedCollections {
        names: vec![Some(text("b")), None, Some(text("a"))],
        tags: HashSet::from([text("zeta"), text("beta"), text("Alpha")]),
        numbers: BTreeSet::from([10, -2, 7]),
        damages: HashSet::from([TreeDamage::Ice, TreeDamage::Blunt, TreeDamage::Fire]),
        costs: HashMap::from([(text("wood"), 2), (text("$gold"), 5)]),
        resist: HashMap::from([(TreeDamage::Ice, 0.25), (TreeDamage::Fire, 0.5)]),
        slots: BTreeMap::from([(2, text("main")), (10, text("back")), (-1, text("off"))]),
        flags: BTreeMap::from([(u64::MAX, true)]),
        actions: vec![SerdeAction {
            name: text("slash"),
            damage_type: SerdeDamage::Fire,
            power: 3,
        }],
        optional: vec![
            None,
            Some(SerdeAction {
                name: text("kick"),
                ..SerdeAction::default()
            }),
        ],
        stats: HashMap::from([(
            text("boss"),
            SerdeStats {
                health: 900,
                speed: 0.5,
            },
        )]),
        maybes: vec![Some(1), None],
        scores: vec![3, 1, 2],
    }
}

#[test]
fn serde_fields_write_the_csharp_fixture() {
    let bytes = tree_fixture("collections.aval");
    assert_eq!(acacia_tree::write(&mut sample()).expect("writes"), bytes);
}

#[test]
fn serde_fields_read_back_to_the_same_value_and_bytes() {
    let bytes = tree_fixture("collections.aval");
    let mut read: BridgedCollections = acacia_tree::read(&bytes, LoadMode::Strict).expect("reads");
    assert_eq!(read, sample());
    assert_eq!(acacia_tree::write(&mut read).expect("rewrites"), bytes);
}

#[test]
fn an_unknown_key_in_a_serde_field_fails_strict_with_its_path() {
    let mut table = acacia_tree::write_table(&mut sample()).expect("writes");
    let Some(Value::Table(stats)) = table.get_mut("stats") else {
        panic!("stats is a table");
    };
    let Some(Value::Table(boss)) = stats.get_mut("boss") else {
        panic!("boss is a table");
    };
    boss.insert(text("armor"), Value::Integer(3));
    let mut read = BridgedCollections::default();
    let error = acacia_tree::read_table_into(&table, &mut read, LoadMode::Strict).expect_err("strict");
    assert_eq!(error.path(), "stats[\"boss\"].armor");
    let mut lenient = BridgedCollections::default();
    acacia_tree::read_table_into(&table, &mut lenient, LoadMode::Lenient).expect("lenient");
    assert_eq!(lenient.stats["boss"].health, 900);
}

#[test]
fn a_missing_serde_field_keeps_its_value() {
    let mut read = sample();
    read.scores.clear();
    let stored = Table::from([(text("scores"), Value::Array(vec![Value::Integer(8)]))]);
    acacia_tree::read_table_into(&stored, &mut read, LoadMode::Strict).expect("reads");
    assert_eq!(read.scores, [8]);
    assert_eq!(read.stats["boss"].health, 900);
}
