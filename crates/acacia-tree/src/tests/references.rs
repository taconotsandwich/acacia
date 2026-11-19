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
    let tables =
        ["Chain", "Game.Dash", "Link", "Blink", "Nope"].map(|value| single("type", name(value)));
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
