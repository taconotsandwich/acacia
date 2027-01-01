//! The managed `TreeSerializerTests.Versions` cases: a type with a nondefault version stores it
//! in `$version`, a newer stored version fails a Strict read and leaves a Lenient one as it
//! was, and the upgrade runs after the known fields with every stored key.

use crate::tree_object;
use crate::types::TreeQuiet;
use acacia_tree::{
    LoadMode, SerializationCallbacks, StoredFields, Table, TreeEnum, TreeError, TreeObject, Upgradable, Value,
};

/// The managed `TreeWeather`, whose `Rain` was once `Rainy` and `Drizzle`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum TreeWeather {
    #[default]
    Clear,
    Rain,
    Snow,
}

impl TreeEnum for TreeWeather {
    const NAME: &'static str = "TreeWeather";
    const MEMBERS: &'static [(&'static str, i64, Self)] = &[
        ("Clear", 0, Self::Clear),
        ("Rain", 1, Self::Rain),
        ("Snow", 2, Self::Snow),
    ];
    const FORMER: &'static [(&'static str, &'static str)] = &[("Rainy", "Rain"), ("Drizzle", "Rain")];

    fn name(self) -> &'static str {
        match self {
            Self::Clear => "Clear",
            Self::Rain => "Rain",
            Self::Snow => "Snow",
        }
    }
}

acacia_tree::enum_codec!(TreeWeather);

/// The managed version-2 `TreeStat` struct, which has no upgrade.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct TreeStat {
    bonus: i32,
    value: i32,
}

tree_object!(
    TreeStat,
    "Acacia.Engine.Tests.TreeStat",
    version = 2,
    upgrade = false,
    callbacks = false,
    [bonus, value]
);

/// The fields of the managed `TreeRenamed` these cases store.
#[derive(Debug, Default)]
struct TreeRenamed {
    coins: i32,
    weather: TreeWeather,
}

tree_object!(TreeRenamed, "Acacia.Engine.Tests.TreeRenamed", [coins, weather]);

/// The managed version-3 `TreeHero`, which records each hook it sees.
#[derive(Debug)]
struct TreeHero {
    forecast: Vec<TreeWeather>,
    level: i32,
    mood: TreeWeather,
    renamed: Option<TreeRenamed>,
    stat: TreeStat,
    titles: Vec<String>,
    calls: Vec<String>,
    names: Vec<String>,
    raw_mood: Option<String>,
    mood_as_enum: bool,
    level_as_text: bool,
    quiet: Option<TreeQuiet>,
}

impl Default for TreeHero {
    fn default() -> Self {
        Self {
            forecast: Vec::new(),
            level: 1,
            mood: TreeWeather::Clear,
            renamed: None,
            stat: TreeStat { bonus: 0, value: 7 },
            titles: Vec::new(),
            calls: Vec::new(),
            names: Vec::new(),
            raw_mood: None,
            mood_as_enum: false,
            level_as_text: false,
            quiet: None,
        }
    }
}

impl Upgradable for TreeHero {
    fn upgrade(&mut self, from_version: i32, stored: &mut StoredFields<'_, '_>) -> Result<(), TreeError> {
        self.calls.push(format!("upgrade {from_version} level {}", self.level));
        self.names = stored.names().map(String::from).collect();
        if from_version < 2
            && let Some(rank) = stored.try_get::<i32>("rank")
        {
            self.level = rank * 10;
        }
        if let Some(legacy) = stored.try_get::<Vec<String>>("legacyTitles") {
            self.titles.extend(legacy);
        }
        self.raw_mood = stored.try_get::<String>("mood");
        self.mood_as_enum = stored.try_get::<TreeWeather>("mood").is_some();
        self.level_as_text = stored.try_get::<String>("level").is_some();
        self.quiet = stored.try_get::<TreeQuiet>("quiet");
        Ok(())
    }
}

impl SerializationCallbacks for TreeHero {
    fn on_after_load(&mut self) -> Result<(), TreeError> {
        self.calls.push(String::from("load"));
        Ok(())
    }
}

tree_object!(
    TreeHero,
    "Acacia.Engine.Tests.TreeHero",
    version = 3,
    upgrade = true,
    callbacks = true,
    [forecast, level, mood, renamed, stat, titles]
);

/// The managed version-1 `TreeKeeper` struct, upgraded in place.
#[derive(Debug, Default)]
struct TreeKeeper {
    kept: i32,
}

impl Upgradable for TreeKeeper {
    fn upgrade(&mut self, _: i32, stored: &mut StoredFields<'_, '_>) -> Result<(), TreeError> {
        if let Some(old) = stored.try_get::<i32>("old") {
            self.kept = old;
        }
        Ok(())
    }
}

tree_object!(
    TreeKeeper,
    "Acacia.Engine.Tests.TreeKeeper",
    version = 1,
    upgrade = true,
    callbacks = false,
    [kept]
);

fn table(entries: Vec<(&str, Value)>) -> Table {
    entries
        .into_iter()
        .map(|(key, value)| (String::from(key), value))
        .collect()
}

fn hero_table(version: i64, mut entries: Vec<(&str, Value)>) -> Table {
    entries.push(("$version", Value::Integer(version)));
    table(entries)
}

fn text(value: &str) -> Value {
    Value::String(String::from(value))
}

fn texts(values: &[&str]) -> Value {
    Value::Array(values.iter().map(|value| text(value)).collect())
}

fn read<T: TreeObject>(stored: &Table, mode: LoadMode) -> Result<T, TreeError> {
    let mut value = T::default();
    acacia_tree::read_table_into(stored, &mut value, mode).map(|()| value)
}

fn strict<T: TreeObject>(stored: &Table) -> T {
    read(stored, LoadMode::Strict).expect("reads strict")
}

fn strict_error<T: TreeObject + core::fmt::Debug>(stored: &Table) -> TreeError {
    read::<T>(stored, LoadMode::Strict).expect_err("fails strict")
}

fn lenient<T: TreeObject>(stored: &Table) -> T {
    read(stored, LoadMode::Lenient).expect("reads lenient")
}

#[test]
fn a_default_version_type_stores_no_version() {
    let quiet = acacia_tree::write_table(&mut TreeQuiet::default()).expect("writes");
    assert!(!quiet.contains_key("$version"));
}

#[test]
fn another_version_is_stored_in_its_own_table() {
    let written = acacia_tree::write_table(&mut TreeHero::default()).expect("writes");
    assert_eq!(written.get("$version"), Some(&Value::Integer(3)));
    let Some(Value::Table(stat)) = written.get("stat") else {
        panic!("stat is a table");
    };
    assert_eq!(stat.get("$version"), Some(&Value::Integer(2)));
}

#[test]
fn a_written_value_reads_back_at_its_own_version() {
    let mut hero = TreeHero {
        level: 4,
        stat: TreeStat { bonus: 1, value: 2 },
        ..TreeHero::default()
    };
    let bytes = acacia_tree::write(&mut hero).expect("writes");
    let read: TreeHero = acacia_tree::read(&bytes, LoadMode::Strict).expect("reads");
    assert_eq!((read.level, read.stat.value, read.stat.bonus), (4, 2, 1));
    assert_eq!(read.calls, ["upgrade 3 level 4", "load"]);
}

#[test]
fn a_newer_stored_version_is_a_strict_error() {
    let error = strict_error::<TreeHero>(&hero_table(4, vec![("level", Value::Integer(9))]));
    assert_eq!(
        (error.path(), error.detail()),
        ("$version", "version 4 is newer than 3, the newest this build reads.")
    );
}

#[test]
fn a_newer_version_of_a_nested_value_names_its_path() {
    let stat = table(vec![("$version", Value::Integer(5)), ("value", Value::Integer(1))]);
    let error = strict_error::<TreeHero>(&hero_table(3, vec![("stat", Value::Table(stat))]));
    assert_eq!(error.path(), "stat.$version");
}

#[test]
fn a_newer_stored_version_leaves_a_lenient_read_as_it_was() {
    let hero: TreeHero = lenient(&hero_table(4, vec![("level", Value::Integer(9))]));
    assert_eq!(hero.level, 1);
    assert!(hero.calls.is_empty());
}

#[test]
fn a_newer_nested_version_keeps_the_nested_value_in_lenient_mode() {
    let stat = table(vec![("$version", Value::Integer(5)), ("value", Value::Integer(1))]);
    let hero: TreeHero = lenient(&hero_table(
        3,
        vec![("level", Value::Integer(2)), ("stat", Value::Table(stat))],
    ));
    assert_eq!((hero.level, hero.stat.value), (2, 7));
}

#[test]
fn a_version_is_a_nonnegative_integer() {
    for version in [Value::Integer(-1), text("number")] {
        let error = strict_error::<TreeHero>(&table(vec![("$version", version)]));
        assert_eq!(error.path(), "$version");
    }
}

#[test]
fn an_unversioned_type_rejects_a_newer_stored_version() {
    let current = acacia_tree::DEFAULT_TREE_VERSION;
    let unsupported = current + 1;
    let stored = table(vec![
        ("$version", Value::Integer(i64::from(unsupported))),
        ("value", Value::Integer(1)),
    ]);
    let error = strict_error::<TreeQuiet>(&stored);
    assert_eq!(
        (error.path(), error.detail()),
        (
            "$version",
            format!("version {unsupported} is newer than {current}, the newest this build reads.").as_str()
        )
    );
    let quiet: TreeQuiet = lenient(&stored);
    assert_eq!(quiet.value, 1);
}

#[test]
fn the_explicit_default_version_reads_on_an_unversioned_type() {
    let version = i64::from(acacia_tree::DEFAULT_TREE_VERSION);
    let stored = table(vec![
        ("$version", Value::Integer(version)),
        ("value", Value::Integer(3)),
    ]);
    assert_eq!(strict::<TreeQuiet>(&stored).value, 3);
}

#[test]
fn an_older_version_without_upgrade_keeps_the_defaults() {
    let stat = table(vec![("value", Value::Integer(4))]);
    let hero: TreeHero = strict(&hero_table(3, vec![("stat", Value::Table(stat))]));
    assert_eq!((hero.stat.value, hero.stat.bonus), (4, 0));
}

#[test]
fn an_older_version_without_upgrade_still_rejects_unknown_keys() {
    let stat = table(vec![("$version", Value::Integer(1)), ("old", Value::Integer(4))]);
    let error = strict_error::<TreeHero>(&hero_table(3, vec![("stat", Value::Table(stat))]));
    assert_eq!((error.path(), error.detail()), ("stat.old", "unknown key."));
}

#[test]
fn upgrade_runs_after_the_known_fields_and_before_after_load() {
    let hero: TreeHero = strict(&table(vec![("level", Value::Integer(5))]));
    assert_eq!(
        hero.calls,
        [
            format!("upgrade {} level 5", acacia_tree::DEFAULT_TREE_VERSION),
            String::from("load")
        ]
    );
}

#[test]
fn upgrade_gets_the_stored_version() {
    let hero: TreeHero = strict(&hero_table(2, vec![("rank", Value::Integer(4))]));
    assert_eq!(hero.calls[0], "upgrade 2 level 1");
    assert_eq!(hero.level, 1);
}

#[test]
fn stored_fields_hold_the_unknown_keys_which_are_then_dropped() {
    let hero: TreeHero = strict(&table(vec![
        ("level", Value::Integer(2)),
        ("rank", Value::Integer(4)),
        ("legacyTitles", texts(&["brave", "quick"])),
    ]));
    assert_eq!(hero.level, 40);
    assert_eq!(hero.titles, ["brave", "quick"]);
    assert_eq!(hero.names, ["legacyTitles", "level", "rank"]);
}

#[test]
fn stored_fields_leave_out_the_reserved_keys() {
    let hero: TreeHero = strict(&hero_table(3, vec![("level", Value::Integer(2))]));
    assert_eq!(hero.names, ["level"]);
}

#[test]
fn try_get_reads_by_the_strict_rules() {
    let hero: TreeHero = strict(&table(vec![("level", Value::Integer(2)), ("rank", text("4"))]));
    assert_eq!(hero.level, 2);
    assert!(!hero.level_as_text);
}

#[test]
fn try_get_reads_strict_in_a_lenient_read_too() {
    let quiet = table(vec![("extra", Value::Integer(1)), ("value", Value::Integer(8))]);
    let stored = table(vec![("quiet", Value::Table(quiet))]);
    assert!(strict::<TreeHero>(&stored).quiet.is_none());
    assert!(lenient::<TreeHero>(&stored).quiet.is_none());
}

#[test]
fn an_unknown_enum_name_is_left_for_upgrade() {
    let hero: TreeHero = strict(&table(vec![
        ("mood", text("Hail")),
        ("forecast", texts(&["Snow", "Sleet"])),
        ("level", Value::Integer(3)),
    ]));
    assert_eq!((hero.mood, hero.level), (TreeWeather::Clear, 3));
    assert!(hero.forecast.is_empty());
    assert_eq!((hero.raw_mood.as_deref(), hero.mood_as_enum), (Some("Hail"), false));
}

#[test]
fn an_unknown_enum_name_in_a_nested_type_is_still_an_error() {
    let renamed = table(vec![("weather", text("Hail"))]);
    let error = strict_error::<TreeHero>(&table(vec![("renamed", Value::Table(renamed))]));
    assert_eq!(error.path(), "renamed.weather");
}

#[test]
fn other_bad_values_are_still_errors() {
    let error = strict_error::<TreeHero>(&table(vec![("level", text("high"))]));
    assert_eq!(error.path(), "level");
}

#[test]
fn a_struct_is_upgraded_in_place() {
    let keeper: TreeKeeper = strict(&table(vec![("old", Value::Integer(6))]));
    assert_eq!(keeper.kept, 6);
}

#[test]
fn try_get_reads_an_object() {
    let quiet = table(vec![("value", Value::Integer(8))]);
    let hero: TreeHero = strict(&table(vec![("quiet", Value::Table(quiet))]));
    assert_eq!(hero.quiet.map(|quiet| quiet.value), Some(8));
}
