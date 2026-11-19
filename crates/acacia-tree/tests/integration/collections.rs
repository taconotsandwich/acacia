#![allow(non_snake_case)]

use crate::support::fixture;
use crate::tree_object;
use crate::types::{TreeAction, TreeDamage, TreeStats};
use acacia_tree::LoadMode;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// The managed `TreeCollections`, field for field: hash and ordered collections both, which
/// write the same trees.
#[derive(Debug, PartialEq)]
struct TreeCollections {
    actions: Vec<TreeAction>,
    costs: HashMap<String, i32>,
    damages: HashSet<TreeDamage>,
    flags: BTreeMap<u64, bool>,
    maybes: Vec<Option<i32>>,
    names: Vec<Option<String>>,
    numbers: BTreeSet<i32>,
    optional: Vec<Option<TreeAction>>,
    resist: HashMap<TreeDamage, f32>,
    scores: Vec<i32>,
    slots: BTreeMap<i32, String>,
    stats: HashMap<String, TreeStats>,
    tags: HashSet<String>,
}

impl Default for TreeCollections {
    fn default() -> Self {
        Self {
            actions: Vec::new(),
            costs: HashMap::from([(String::from("$gold"), 5), (String::from("wood"), 2)]),
            damages: HashSet::from([TreeDamage::Ice, TreeDamage::Blunt]),
            flags: BTreeMap::from([(u64::MAX, true)]),
            maybes: Vec::new(),
            names: vec![Some(String::from("b")), Some(String::from("a"))],
            numbers: BTreeSet::from([10, -2, 7]),
            optional: Vec::new(),
            resist: HashMap::from([(TreeDamage::Fire, 0.5)]),
            scores: vec![3, 1, 2],
            slots: BTreeMap::from([(-1, String::from("off")), (2, String::from("main"))]),
            stats: HashMap::new(),
            tags: HashSet::from([String::from("zeta"), String::from("Alpha")]),
        }
    }
}

tree_object!(
    TreeCollections,
    "Acacia.Engine.Tests.TreeCollections",
    [
        actions, costs, damages, flags, maybes, names, numbers, optional, resist, scores, slots,
        stats, tags
    ]
);

fn text(value: &str) -> String {
    String::from(value)
}

/// The value the managed fixture test writes.
fn sample() -> TreeCollections {
    TreeCollections {
        names: vec![Some(text("b")), None, Some(text("a"))],
        tags: HashSet::from([text("zeta"), text("beta"), text("Alpha")]),
        numbers: BTreeSet::from([10, -2, 7]),
        damages: HashSet::from([TreeDamage::Ice, TreeDamage::Blunt, TreeDamage::Fire]),
        costs: HashMap::from([(text("wood"), 2), (text("$gold"), 5)]),
        resist: HashMap::from([(TreeDamage::Ice, 0.25), (TreeDamage::Fire, 0.5)]),
        slots: BTreeMap::from([(2, text("main")), (10, text("back")), (-1, text("off"))]),
        flags: BTreeMap::from([(u64::MAX, true)]),
        actions: vec![TreeAction {
            name: text("slash"),
            damageType: TreeDamage::Fire,
            power: 3,
        }],
        optional: vec![
            None,
            Some(TreeAction {
                name: text("kick"),
                ..TreeAction::default()
            }),
        ],
        stats: HashMap::from([(
            text("boss"),
            TreeStats {
                health: 900,
                speed: 0.5,
            },
        )]),
        maybes: vec![Some(1), None],
        ..TreeCollections::default()
    }
}

#[test]
fn collections_write_the_csharp_fixture() {
    let bytes = fixture("collections.aval");
    assert_eq!(acacia_tree::write(&mut sample()).expect("writes"), bytes);
}

#[test]
fn collections_read_back_to_the_same_value_and_bytes() {
    let bytes = fixture("collections.aval");
    let mut read: TreeCollections = acacia_tree::read(&bytes, LoadMode::Strict).expect("reads");
    assert_eq!(read, sample());
    assert_eq!(acacia_tree::write(&mut read).expect("rewrites"), bytes);
}

#[test]
fn invalid_collections_fail_strict_with_the_managed_path() {
    let cases = [
        ("set_duplicate", "numbers[1]", "the element appears twice."),
        (
            "key_lone_dollar",
            "costs[\"$gold\"]",
            "Dictionary key '$gold' starts with a single '$', which is reserved.",
        ),
        (
            "key_not_canonical",
            "slots[\"+2\"]",
            "Dictionary key '+2' is not an integer in canonical decimal form.",
        ),
        (
            "key_duplicate_decoded",
            "resist[\"fire\"]",
            "the key appears twice.",
        ),
    ];
    for (name, path, detail) in cases {
        let bytes = fixture(&format!("{name}.invalid.aval"));
        let error = acacia_tree::read::<TreeCollections>(&bytes, LoadMode::Strict).expect_err(name);
        assert_eq!((error.path(), error.detail()), (path, detail), "{name}");
    }
}

#[test]
fn a_repeated_set_element_keeps_the_field_lenient() {
    let bytes = fixture("set_duplicate.invalid.aval");
    let read: TreeCollections = acacia_tree::read(&bytes, LoadMode::Lenient).expect("lenient");
    assert_eq!(read.numbers, BTreeSet::from([-2, 7, 10]));
}
