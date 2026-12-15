use super::*;
use alloc::borrow::ToOwned;
use alloc::string::ToString;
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
    nested.insert("node".to_owned(), acacia_binary::Value::String("old".to_owned()));
    let mut table = acacia_binary::Table::new();
    table.insert("target".to_owned(), acacia_binary::Value::String("old".to_owned()));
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
        table["targets"].as_array().and_then(|items| items[0].as_str()),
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

#[test]
fn former_script_names_resolve_merge_once_and_leave_with_their_script() {
    let mut walker = ScriptReferenceFieldRegistry::new();
    walker.register_script("game::Walker", Vec::new()).unwrap();
    walker.register_former_script_names("game::Walker", vec!["game::Mover".to_owned()]);
    assert_eq!(walker.current_script_name("game::Mover"), Some("game::Walker"));
    assert_eq!(walker.current_script_name("game::Walker"), None);

    let mut merged = ScriptReferenceFieldRegistry::new();
    merged.merge(&walker).unwrap();
    assert_eq!(merged.current_script_name("game::Mover"), Some("game::Walker"));

    let mut runner = ScriptReferenceFieldRegistry::new();
    runner.register_script("game::Runner", Vec::new()).unwrap();
    runner.register_former_script_names("game::Runner", vec!["game::Mover".to_owned()]);
    let error = merged.merge(&runner).unwrap_err();
    assert!(matches!(error, ScriptReferenceRegistryError::ClaimedFormerName { .. }));
    assert!(
        error.to_string().contains("which another script already has or claims"),
        "{error}"
    );
    let mut mover = ScriptReferenceFieldRegistry::new();
    mover.register_script("game::Mover", Vec::new()).unwrap();
    assert!(merged.merge(&mover).is_err());
    assert!(!merged.contains_script("game::Runner") && !merged.contains_script("game::Mover"));

    assert!(merged.remove_script("game::Walker"));
    assert_eq!(merged.current_script_name("game::Mover"), None);
}

#[test]
fn former_keys_use_declared_precedence_and_remove_every_alias() {
    use acacia_binary::{Table, Value};

    let mut registry = ScriptReferenceFieldRegistry::new();
    registry.register_former_keys(
        "game::Mover",
        vec![("speed".to_owned(), vec!["velocity".to_owned(), "rate".to_owned()])],
    );
    for (current, expected) in [(None, 2), (Some(1), 1)] {
        let mut table = Table::from_iter([
            ("velocity".to_owned(), Value::Integer(2)),
            ("rate".to_owned(), Value::Integer(3)),
            ("other".to_owned(), Value::Integer(4)),
        ]);
        if let Some(value) = current {
            table.insert("speed".to_owned(), Value::Integer(value));
        }
        let original = table.clone();
        registry.rename_former_keys("game::Unregistered", &mut table);
        assert_eq!(table, original);
        registry.rename_former_keys("game::Mover", &mut table);
        assert_eq!(
            table,
            Table::from_iter([
                ("speed".to_owned(), Value::Integer(expected)),
                ("other".to_owned(), Value::Integer(4)),
            ])
        );
        let renamed = table.clone();
        registry.rename_former_keys("game::Mover", &mut table);
        assert_eq!(table, renamed);
    }
}
