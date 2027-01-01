//! How a `#[serializable]` type names what it stores: keys from field names, skipped
//! fields, former field and member names, and the canonical names.

use acacia_script_rs::script::serializable;
use acacia_tree::{LoadMode, Table, TreeEnum, TreeObject, Value};

#[serializable(name = "Tests.Element")]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Element {
    #[default]
    Fire,
    #[formerly_named("Frost")]
    Ice,
}

#[serializable]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Season {
    #[default]
    Spring,
}

#[serializable]
#[derive(Debug, Default, PartialEq)]
struct Plain {
    #[formerly_named("old_level", "older_level")]
    level: i32,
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
    acacia_tree::read_table_into(stored, &mut read, LoadMode::Strict).expect("reads");
    read
}

#[test]
fn keys_are_the_field_names() {
    let mut plain = Plain {
        level: 3,
        coins: 40,
        move_speed: 1.5,
        element: Element::Ice,
        r#type: String::from("knight"),
        cache: 9,
    };
    assert_eq!(
        acacia_tree::write_table(&mut plain).expect("writes"),
        table(&[
            ("coins", Value::Integer(40)),
            ("element", text("Ice")),
            ("level", Value::Integer(3)),
            ("move_speed", Value::Float(1.5)),
            ("type", text("knight")),
        ])
    );
}

#[test]
fn a_skipped_field_keeps_its_value_on_read() {
    let mut read = Plain {
        cache: 9,
        ..Plain::default()
    };
    acacia_tree::read_table_into(&table(&[("coins", Value::Integer(2))]), &mut read, LoadMode::Strict).expect("reads");
    assert_eq!((read.coins, read.cache), (2, 9));
}

#[test]
fn a_former_field_name_fills_the_field_and_the_current_name_wins() {
    assert_eq!(strict(&table(&[("old_level", Value::Integer(4))])).level, 4);
    assert_eq!(strict(&table(&[("older_level", Value::Integer(5))])).level, 5);
    let both = table(&[("level", Value::Integer(6)), ("old_level", Value::Integer(4))]);
    assert_eq!(strict(&both).level, 6);
}

#[test]
fn an_unknown_key_fails_strict_but_a_former_name_does_not() {
    let stored = table(&[("old_level", Value::Integer(4)), ("bogus", Value::Integer(1))]);
    let mut read = Plain::default();
    let error = acacia_tree::read_table_into(&stored, &mut read, LoadMode::Strict).expect_err("strict");
    assert_eq!((error.path(), error.detail()), ("bogus", "unknown key."));
}

#[test]
fn a_former_member_name_reads_as_the_current_member() {
    assert_eq!(strict(&table(&[("element", text("Frost"))])).element, Element::Ice);
    assert_eq!(strict(&table(&[("element", text("frost"))])).element, Element::Ice);
    assert_eq!(strict(&table(&[("element", Value::Integer(1))])).element, Element::Ice);
}

#[test]
fn an_unknown_member_names_the_simple_enum_name() {
    let mut read = Plain::default();
    let stored = table(&[("element", text("Water"))]);
    let error = acacia_tree::read_table_into(&stored, &mut read, LoadMode::Strict).expect_err("strict");
    assert_eq!(
        (error.path(), error.detail()),
        ("element", "'Water' is not a Element member.")
    );
}

#[test]
fn the_canonical_names_follow_the_arguments() {
    assert_eq!(Plain::NAME, "integration::Plain");
    assert_eq!(Plain::SIMPLE_NAME, "integration::Plain");
    assert_eq!(Plain::TYPE_ID, acacia_tree::type_id("integration::Plain"));
    assert_eq!((Element::NAME, Element::SIMPLE_NAME), ("Tests.Element", "Element"));
    assert_eq!((Season::NAME, Season::SIMPLE_NAME), ("integration::Season", "Season"));
    assert_eq!(Element::FORMER, [("Frost", "Ice")]);
    assert_eq!(
        Element::MEMBERS
            .iter()
            .map(|member| (member.0, member.1))
            .collect::<Vec<_>>(),
        [("Fire", 0), ("Ice", 1)]
    );
}
