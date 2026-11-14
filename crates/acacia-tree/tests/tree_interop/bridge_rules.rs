//! The managed read rules on serde types: a missing key keeps the value, a map or list is
//! replaced whole, an unknown key fails only a Strict read, a Lenient read keeps each key
//! that does not read, and errors carry the managed paths and messages.

use crate::bridged_object;
use acacia_tree::{LoadMode, Table, TreeError, Value};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
enum Mood {
    #[default]
    Calm,
    BrightRed,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
enum Shape {
    Dot,
    Circle { radius: f32 },
    Pair(i32, i32),
    Tag(String),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Inner {
    a: i32,
    b: i32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Settings {
    inner: Inner,
    keys: BTreeMap<String, i32>,
    list: Vec<i32>,
    maybe: Option<Inner>,
    name: String,
    volume: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            inner: Inner { a: 1, b: 2 },
            keys: BTreeMap::from([(String::from("y"), 2)]),
            list: vec![1, 2],
            maybe: Some(Inner { a: 3, b: 4 }),
            name: String::from("old"),
            volume: 1.0,
        }
    }
}

#[derive(Debug, Default, PartialEq)]
struct Holder {
    settings: Settings,
}

bridged_object!(Holder, "Bridge.Settings", [settings]);

#[derive(Debug, Default, PartialEq)]
struct Variety {
    by_id: BTreeMap<i32, String>,
    by_mood: BTreeMap<Mood, i32>,
    letter: char,
    mood: Mood,
    shapes: Vec<Shape>,
    wide: i128,
}

bridged_object!(
    Variety,
    "Bridge.Variety",
    [by_id, by_mood, letter, mood, shapes, wide]
);

fn tree(entries: &[(&str, Value)]) -> Value {
    Value::Table(
        entries
            .iter()
            .map(|(key, value)| (String::from(*key), value.clone()))
            .collect(),
    )
}

fn int(number: i64) -> Value {
    Value::Integer(number)
}

fn text(value: &str) -> Value {
    Value::String(String::from(value))
}

/// Reads `fields` into a default `T` under the one field `key`.
fn read_fields<T: acacia_tree::TreeObject>(
    fields: &[(&str, Value)],
    mode: LoadMode,
) -> Result<T, TreeError> {
    let Value::Table(table) = tree(fields) else {
        unreachable!("a table");
    };
    let mut value = T::default();
    acacia_tree::read_table_into(&table, &mut value, mode).map(|()| value)
}

fn settings(stored: Value, mode: LoadMode) -> Result<Settings, TreeError> {
    read_fields::<Holder>(&[("settings", stored)], mode).map(|holder| holder.settings)
}

fn strict_error(stored: Value) -> String {
    settings(stored, LoadMode::Strict)
        .expect_err("fails Strict")
        .to_string()
}

#[test]
fn a_struct_writes_a_sorted_table_of_native_leaves() {
    let table = acacia_tree::write_table(&mut Holder::default()).expect("writes");
    let inner = |a, b| tree(&[("a", int(a)), ("b", int(b))]);
    let expected = tree(&[
        ("inner", inner(1, 2)),
        ("keys", tree(&[("y", int(2))])),
        ("list", Value::Array(vec![int(1), int(2)])),
        ("maybe", inner(3, 4)),
        ("name", text("old")),
        ("volume", Value::Float(1.0)),
    ]);
    assert_eq!(table.get("settings"), Some(&expected));
}

#[test]
fn a_missing_key_keeps_the_current_value() {
    let stored = tree(&[
        ("inner", tree(&[("a", int(5))])),
        ("maybe", tree(&[("b", int(9))])),
        ("volume", Value::Float(0.5)),
    ]);
    let read = settings(stored, LoadMode::Strict).expect("reads");
    assert_eq!(
        read,
        Settings {
            inner: Inner { a: 5, b: 2 },
            maybe: Some(Inner { a: 3, b: 9 }),
            volume: 0.5,
            ..Settings::default()
        }
    );
}

#[test]
fn a_map_a_list_and_null_replace_the_value_whole() {
    let stored = tree(&[
        ("keys", tree(&[("x", int(1))])),
        ("list", Value::Array(vec![int(9)])),
        ("maybe", acacia_tree::null()),
    ]);
    let read = settings(stored, LoadMode::Strict).expect("reads");
    assert_eq!(read.keys, BTreeMap::from([(String::from("x"), 1)]));
    assert_eq!(read.list, [9]);
    assert_eq!(read.maybe, None);
    assert_eq!(read.inner, Inner { a: 1, b: 2 });
}

#[test]
fn an_unknown_key_fails_strict_after_the_nested_tables() {
    let nested = tree(&[("bogus", int(1)), ("inner", tree(&[("zzz", int(1))]))]);
    assert_eq!(
        strict_error(nested.clone()),
        "settings.inner.zzz: unknown key."
    );
    assert_eq!(
        strict_error(tree(&[("bogus", int(1)), ("name", text("x"))])),
        "settings.bogus: unknown key."
    );
    let read = settings(nested, LoadMode::Lenient).expect("Lenient drops it");
    assert_eq!(read, Settings::default());
}

#[test]
fn a_lenient_read_keeps_each_key_that_does_not_read() {
    let stored = tree(&[
        ("inner", tree(&[("a", text("x")), ("b", int(9))])),
        ("keys", tree(&[("$gold", int(1))])),
        ("name", text("new")),
        ("volume", text("loud")),
    ]);
    assert_eq!(
        strict_error(stored.clone()),
        "settings.inner.a: Expected an integer, found the string 'x'."
    );
    let read = settings(stored, LoadMode::Lenient).expect("reads");
    assert_eq!(
        read,
        Settings {
            inner: Inner { a: 1, b: 9 },
            name: String::from("new"),
            ..Settings::default()
        }
    );
}

#[test]
fn errors_carry_the_managed_paths_and_messages() {
    assert_eq!(
        strict_error(tree(&[("keys", tree(&[("$gold", int(1))]))])),
        "settings.keys[\"$gold\"]: Dictionary key '$gold' starts with a single '$', which is reserved."
    );
    assert_eq!(
        strict_error(tree(&[("list", Value::Array(vec![int(1), int(1 << 40)]))])),
        "settings.list[1]: Expected an integer in Int32 range (-2147483648 to 2147483647), found the integer 1099511627776."
    );
    assert_eq!(
        strict_error(tree(&[("volume", Value::Float(1e300))])),
        "settings.volume: Expected a number in Single range, found the number 1E+300."
    );
    let mut broken = Holder::default();
    broken.settings.volume = f32::NAN;
    let error = acacia_tree::write_table(&mut broken).expect_err("NaN");
    assert_eq!(
        error.to_string(),
        "settings.volume: NaN is not a finite number."
    );
}

#[test]
fn enums_write_names_and_read_names_snake_case_or_index() {
    let mut variety = Variety {
        by_id: BTreeMap::from([(-1, String::from("minus"))]),
        by_mood: BTreeMap::from([(Mood::BrightRed, 2)]),
        letter: 'x',
        mood: Mood::BrightRed,
        shapes: vec![
            Shape::Dot,
            Shape::Circle { radius: 0.5 },
            Shape::Pair(1, 2),
            Shape::Tag(String::from("t")),
        ],
        wide: 0,
    };
    let error = acacia_tree::write_table(&mut variety).expect_err("i128");
    assert_eq!(
        error.to_string(),
        "wide: 128-bit integers have no stored form."
    );

    let fields = [
        ("by_id", tree(&[("-1", text("minus"))])),
        ("by_mood", tree(&[("bright_red", int(2))])),
        ("letter", text("x")),
        ("mood", int(1)),
        (
            "shapes",
            Value::Array(vec![
                text("dot"),
                tree(&[("Circle", tree(&[("radius", Value::Float(0.5))]))]),
                tree(&[("Pair", Value::Array(vec![int(1), int(2)]))]),
                tree(&[("Tag", text("t"))]),
            ]),
        ),
    ];
    let read: Variety = read_fields(&fields, LoadMode::Strict).expect("reads");
    variety.wide = 0;
    assert_eq!(read, variety);

    let error =
        read_fields::<Variety>(&[("mood", text("Purple"))], LoadMode::Strict).expect_err("member");
    assert_eq!(error.to_string(), "mood: 'Purple' is not a Mood member.");
    let error = read_fields::<Variety>(&[("by_id", tree(&[("+1", text("x"))]))], LoadMode::Strict)
        .expect_err("canonical");
    assert_eq!(
        error.to_string(),
        "by_id[\"+1\"]: Dictionary key '+1' is not an integer in canonical decimal form."
    );
    let error = read_fields::<Variety>(
        &[("shapes", Value::Array(vec![text("Tag")]))],
        LoadMode::Strict,
    )
    .expect_err("payload");
    assert_eq!(
        error.to_string(),
        "shapes[0]: Variant 'Tag' holds a value, stored as {\"Tag\": value}."
    );
}

#[test]
fn map_keys_and_chars_follow_the_native_key_rules() {
    let mut holder = Holder::default();
    holder.settings.keys = BTreeMap::from([(String::from("$gold"), 1)]);
    let table = acacia_tree::write_table(&mut holder).expect("writes");
    let Some(Value::Table(stored)) = table.get("settings") else {
        panic!("settings is a table");
    };
    assert_eq!(stored.get("keys"), Some(&tree(&[("$$gold", int(1))])));
    let bytes = acacia_tree::write(&mut holder).expect("writes");
    let read: Holder = acacia_tree::read(&bytes, LoadMode::Strict).expect("reads");
    assert_eq!(read, holder);

    let mut variety = Variety {
        letter: '\u{1F600}',
        ..Variety::default()
    };
    let error = acacia_tree::write_table(&mut variety).expect_err("wide char");
    assert_eq!(
        error.to_string(),
        "letter: U+1F600 needs two UTF-16 units, but a char holds one."
    );
}

/// An upgradable owner of a serde field: a member name the enum no longer has leaves the
/// field for the upgrade.
#[derive(Debug, Default, PartialEq)]
struct Upgraded {
    mood: Mood,
}

acacia_tree::object_codec!(Upgraded);

impl acacia_tree::TreeObject for Upgraded {
    const NAME: &'static str = "Bridge.Upgraded";

    fn write_fields(&mut self, writer: &mut acacia_tree::TreeWriter) -> Result<Table, TreeError> {
        let mut table = Table::new();
        acacia_tree::via_serde::write_field(writer, &mut table, "mood", &self.mood)?;
        Ok(table)
    }

    fn read_fields<'a>(
        &mut self,
        reader: &mut acacia_tree::TreeReader<'a>,
        table: &'a Table,
        _: usize,
    ) -> Result<(), TreeError> {
        let mut found = 0;
        acacia_tree::via_serde::read_upgradable_field(
            reader,
            table,
            &mut found,
            "mood",
            &[],
            &mut self.mood,
        )
    }
}

#[test]
fn an_upgradable_field_skips_a_name_that_is_not_a_member() {
    let read: Upgraded = read_fields(&[("mood", text("Purple"))], LoadMode::Strict).expect("skips");
    assert_eq!(read.mood, Mood::Calm);
    let read: Upgraded =
        read_fields(&[("mood", text("BrightRed"))], LoadMode::Strict).expect("reads");
    assert_eq!(read.mood, Mood::BrightRed);
}
