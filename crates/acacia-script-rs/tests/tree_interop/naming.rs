//! How a `#[serializable]` type names what it stores: keys from field names, `rename_all`
//! and `#[key]`, skipped fields, former field and member names, and the canonical names.

use acacia_script_rs::serializable;
use acacia_script_rs::tree::{self, LoadMode, Table, TreeEnum, TreeObject, Value};

#[serializable(name = "Tests.Element")]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Element {
    #[default]
    Fire,
    #[formerly_named("Frost")]
    Ice,
}

#[serializable(rename_all = "PascalCase")]
#[derive(Debug, Default, PartialEq)]
struct Plain {
    #[formerly_named("old_level", "older_level")]
    level: i32,
    #[key = "gold"]
    coins: i64,
    move_speed: f32,
    element: Element,
    r#type: String,
    #[non_serialized]
    cache: u32,
}

fn table(entries: &[(&str, Value)]) -> Table {
    entries
        .iter()
        .map(|(key, value)| (String::from(*key), value.clone()))
        .collect()
}

fn text(value: &str) -> Value {
    Value::String(String::from(value))
}

fn strict(stored: &Table) -> Plain {
    let mut read = Plain::default();
    tree::read_table_into(stored, &mut read, LoadMode::Strict).expect("reads");
    read
}

#[test]
fn keys_come_from_the_field_names_rename_all_and_key() {
    let mut plain = Plain {
        level: 3,
        coins: 40,
        move_speed: 1.5,
        element: Element::Ice,
        r#type: String::from("knight"),
        cache: 9,
    };
    assert_eq!(
        tree::write_table(&mut plain).expect("writes"),
        table(&[
            ("Element", text("Ice")),
            ("Level", Value::Integer(3)),
            ("MoveSpeed", Value::Float(1.5)),
            ("Type", text("knight")),
            ("gold", Value::Integer(40)),
        ])
    );
}

#[test]
fn a_skipped_field_keeps_its_value_on_read() {
    let mut read = Plain {
        cache: 9,
        ..Plain::default()
    };
    tree::read_table_into(
        &table(&[("gold", Value::Integer(2))]),
        &mut read,
        LoadMode::Strict,
    )
    .expect("reads");
    assert_eq!((read.coins, read.cache), (2, 9));
}

#[test]
fn a_former_field_name_fills_the_field_and_the_current_name_wins() {
    assert_eq!(strict(&table(&[("old_level", Value::Integer(4))])).level, 4);
    assert_eq!(
        strict(&table(&[("older_level", Value::Integer(5))])).level,
        5
    );
    let both = table(&[
        ("Level", Value::Integer(6)),
        ("old_level", Value::Integer(4)),
    ]);
    assert_eq!(strict(&both).level, 6);
}

#[test]
fn an_unknown_key_fails_strict_but_a_former_name_does_not() {
    let stored = table(&[
        ("old_level", Value::Integer(4)),
        ("bogus", Value::Integer(1)),
    ]);
    let mut read = Plain::default();
    let error = tree::read_table_into(&stored, &mut read, LoadMode::Strict).expect_err("strict");
    assert_eq!((error.path(), error.detail()), ("bogus", "unknown key."));
}

#[test]
fn a_former_member_name_reads_as_the_current_member() {
    assert_eq!(
        strict(&table(&[("Element", text("Frost"))])).element,
        Element::Ice
    );
    assert_eq!(
        strict(&table(&[("Element", text("frost"))])).element,
        Element::Ice
    );
    assert_eq!(
        strict(&table(&[("Element", Value::Integer(1))])).element,
        Element::Ice
    );
}

#[test]
fn an_unknown_member_names_the_simple_enum_name() {
    let mut read = Plain::default();
    let stored = table(&[("Element", text("Water"))]);
    let error = tree::read_table_into(&stored, &mut read, LoadMode::Strict).expect_err("strict");
    assert_eq!(
        (error.path(), error.detail()),
        ("Element", "'Water' is not a Element member.")
    );
}

#[test]
fn the_canonical_names_follow_the_arguments() {
    assert_eq!(Plain::NAME, "tree_interop::Plain");
    assert_eq!(Plain::SIMPLE_NAME, "tree_interop::Plain");
    assert_eq!(Plain::TYPE_ID, tree::type_id("tree_interop::Plain"));
    assert_eq!(Element::TYPE_NAME, "Element");
    assert_eq!(Element::FORMER, [("Frost", "Ice")]);
    assert_eq!(
        Element::MEMBERS
            .iter()
            .map(|member| (member.0, member.1))
            .collect::<Vec<_>>(),
        [("Fire", 0), ("Ice", 1)]
    );
}
