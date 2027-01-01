//! `version`, former type names and the `Upgradable` hook, found by the derive like the
//! callbacks: an older tree is upgraded with every key it stored, before `on_after_load`.

use crate::support::authored_fixture;
use acacia_script_rs::script::serializable;
use acacia_tree::{LoadMode, SerializationCallbacks, StoredFields, Table, TreeError, TreeObject, Upgradable, Value};

#[serializable(name = "Tests.Hero", version = 2)]
#[formerly_named("Tests.Champion")]
#[derive(Debug, Default, PartialEq)]
struct Hero {
    #[formerly_named("hp")]
    health: i32,
    rank: Rank,
    #[non_serialized]
    log: Vec<String>,
}

#[serializable]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Rank {
    #[default]
    Squire,
    Knight,
}

impl Upgradable for Hero {
    fn upgrade(&mut self, from_version: i32, stored: &mut StoredFields<'_, '_>) -> Result<(), TreeError> {
        if stored.names().any(|name| name == "cursed") {
            return Err(TreeError::new("a cursed hero has no upgrade."));
        }
        if from_version < 2 {
            if let Some(mana) = stored.try_get::<i32>("mana") {
                self.health += mana;
            }
            if stored.try_get::<String>("rank").as_deref() == Some("Paladin") {
                self.rank = Rank::Knight;
            }
        }
        self.log.push(format!("upgrade v{from_version}"));
        Ok(())
    }
}

impl SerializationCallbacks for Hero {
    fn on_after_load(&mut self) -> Result<(), TreeError> {
        self.log.push(String::from("load"));
        Ok(())
    }
}

fn table(entries: &[(&str, Value)]) -> Table {
    entries
        .iter()
        .map(|(key, value)| (String::from(*key), value.clone()))
        .collect()
}

fn read(stored: &Table, mode: LoadMode) -> Result<Hero, TreeError> {
    let mut hero = Hero::default();
    acacia_tree::read_table_into(stored, &mut hero, mode).map(|()| hero)
}

#[test]
fn the_version_and_former_names_are_the_type_constants() {
    assert_eq!(Hero::VERSION, 2);
    assert_eq!(Hero::FORMER_NAMES, ["Tests.Champion"]);
    assert_eq!(Hero::SIMPLE_NAME, "Hero");
    assert_eq!(Hero::TYPE_ID, acacia_tree::type_id("Tests.Hero"));
}

#[test]
fn a_version_above_one_is_stored() {
    let mut hero = Hero {
        health: 7,
        ..Hero::default()
    };
    assert_eq!(
        acacia_tree::write_table(&mut hero).expect("writes"),
        table(&[
            ("$version", Value::Integer(2)),
            ("health", Value::Integer(7)),
            ("rank", Value::String(String::from("Squire"))),
        ])
    );
}

#[test]
fn an_older_tree_is_upgraded_before_after_load() {
    let stored = table(&[
        ("$version", Value::Integer(1)),
        ("hp", Value::Integer(10)),
        ("mana", Value::Integer(5)),
        ("rank", Value::String(String::from("Paladin"))),
    ]);
    let hero = read(&stored, LoadMode::Strict).expect("reads");
    assert_eq!((hero.health, hero.rank), (15, Rank::Knight));
    assert_eq!(hero.log, ["upgrade v1", "load"]);
}

#[test]
fn a_current_tree_still_runs_the_upgrade_at_its_version() {
    let stored = table(&[("$version", Value::Integer(2)), ("health", Value::Integer(3))]);
    let hero = read(&stored, LoadMode::Strict).expect("reads");
    assert_eq!(hero.health, 3);
    assert_eq!(hero.log, ["upgrade v2", "load"]);
}

#[test]
fn an_upgrade_that_fails_fails_the_read_before_after_load() {
    let mut hero = Hero::default();
    let stored = table(&[("cursed", Value::Boolean(true))]);
    let error = acacia_tree::read_table_into(&stored, &mut hero, LoadMode::Strict).expect_err("refused");
    assert_eq!(error, TreeError::new("a cursed hero has no upgrade."));
    assert!(hero.log.is_empty());
}

#[test]
fn a_newer_tree_is_a_strict_error() {
    let stored = table(&[("$version", Value::Integer(3))]);
    assert!(read(&stored, LoadMode::Strict).is_err());
    assert_eq!(read(&stored, LoadMode::Lenient).expect("lenient"), Hero::default());
}

/// The managed `TreeStat`, at its current version 2.
#[serializable(name = "Acacia.Engine.Tests.TreeStat", version = 2)]
#[derive(Debug, Default, PartialEq)]
struct TreeStat {
    value: i32,
    bonus: i32,
}

/// The managed `TreeHero` as an older build stored it, at the default version: the `rank` and
/// `legacyTitles` the version-3 type upgrades from, around a current `TreeStat`.
#[serializable(name = "Acacia.Engine.Tests.TreeHero")]
#[derive(Debug, Default, PartialEq)]
struct LegacyHero {
    level: i32,
    legacy_titles: Vec<String>,
    rank: i32,
    stat: TreeStat,
}

#[test]
fn an_older_tree_the_rust_side_writes_is_the_one_the_managed_side_upgrades() {
    let mut legacy = LegacyHero {
        level: 3,
        legacy_titles: vec![String::from("Squire"), String::from("Knight")],
        rank: 4,
        stat: TreeStat { value: 9, bonus: 1 },
    };
    let written = acacia_tree::write_table(&mut legacy).expect("writes");
    assert!(!written.contains_key("$version"));
    assert_eq!(
        written["stat"],
        Value::Table(table(&[
            ("$version", Value::Integer(2)),
            ("bonus", Value::Integer(1)),
            ("value", Value::Integer(9)),
        ]))
    );
    let bytes = authored_fixture(
        "aval/tree/versioned.rust.aval",
        &acacia_tree::write(&mut legacy).expect("writes"),
    );
    let read: LegacyHero = acacia_tree::read(&bytes, LoadMode::Strict).expect("reads");
    assert_eq!(read, legacy);
}
