use super::*;
use alloc::borrow::ToOwned;
use alloc::vec;

#[test]
fn remaps_direct_sequence_and_nested_dictionary_references() {
    let mut registry = ScriptReferenceFieldRegistry::new();
    registry
        .register_script(
            "game::Refs",
            vec![
                ScriptReferenceField::direct("target"),
                ScriptReferenceField {
                    name: "targets".to_owned(),
                    shape: ScriptReferenceFieldShape::Sequence(ScriptReferenceValueShape::Direct),
                },
                ScriptReferenceField {
                    name: "lookup".to_owned(),
                    shape: ScriptReferenceFieldShape::Dictionary {
                        key: None,
                        value: Some(ScriptReferenceValueShape::Nested(vec!["node".to_owned()])),
                    },
                },
            ],
        )
        .unwrap();
    let mut nested = acacia_binary::Table::new();
    nested.insert(
        "node".to_owned(),
        acacia_binary::Value::String("old".to_owned()),
    );
    let mut table = acacia_binary::Table::new();
    table.insert(
        "target".to_owned(),
        acacia_binary::Value::String("old".to_owned()),
    );
    table.insert(
        "targets".to_owned(),
        acacia_binary::Value::Array(vec![acacia_binary::Value::String("old".to_owned())]),
    );
    table.insert(
        "lookup".to_owned(),
        acacia_binary::Value::Table(acacia_binary::Table::from_iter([(
            "key".to_owned(),
            acacia_binary::Value::Table(nested),
        )])),
    );

    registry
        .remap_node_references("game::Refs", &mut table, |stored| {
            (stored == "old").then(|| "new".to_owned())
        })
        .unwrap();

    assert_eq!(table["target"].as_str(), Some("new"));
    assert_eq!(
        table["targets"]
            .as_array()
            .and_then(|items| items[0].as_str()),
        Some("new")
    );
    assert_eq!(
        table["lookup"]
            .as_table()
            .and_then(|lookup| lookup["key"].as_table())
            .and_then(|entry| entry["node"].as_str()),
        Some("new")
    );
}

#[test]
fn rejects_duplicate_script_owners() {
    let mut registry = ScriptReferenceFieldRegistry::new();
    registry.register_script("game::A", Vec::new()).unwrap();
    assert!(registry.register_script("game::A", Vec::new()).is_err());
}
