//! Set and map `#[field]`s: a set is read from an array of its elements, a map
//! from an array of `{ Key, Value }` rows, both captured in set order, and both
//! reach the manifest, the reference-field projection and the canonical
//! dynamic-field metadata in the shape C# gives a `HashSet` and a `Dictionary`.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use acacia_binary::binary_value::encode_table;
use acacia_binary::{Table, Value};
use acacia_script_manifest::FieldContainer;
use acacia_script_rs::__private::{
    AuthoredFieldError, AuthoredScriptFields, CaptureScriptFields, DeserializeFields,
};
use acacia_script_rs::{NodeRef, script, serializable};
use acacia_scripting_core::{ScriptReferenceFieldShape, ScriptReferenceValueShape};

use super::{derived, load};

#[serializable]
#[derive(Clone, Debug, Default, PartialEq)]
struct Slot {
    count: i32,
    label: String,
}

#[serializable]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Rarity {
    #[default]
    Common,
    Rare,
}

#[serializable]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Cell {
    x: i32,
    y: i32,
}

#[script]
#[derive(Default, Clone, Debug)]
struct Inventory {
    #[field(formerly_named("stock"))]
    counts: BTreeMap<String, i32>,
    #[field]
    slots: HashMap<u32, Slot>,
    #[field]
    tags: HashSet<String>,
    #[field]
    rarities: BTreeSet<Rarity>,
    #[field]
    cells: BTreeMap<Cell, String>,
    #[field]
    doors: BTreeMap<String, NodeRef>,
}

fn authored(entries: &[(&str, Value)]) -> AuthoredScriptFields {
    let table: Table = entries
        .iter()
        .map(|(key, value)| ((*key).to_string(), value.clone()))
        .collect();
    AuthoredScriptFields::parse(&encode_table(&table).unwrap()).unwrap()
}

fn table(entries: &[(&str, Value)]) -> Value {
    Value::Table(
        entries
            .iter()
            .map(|(key, value)| ((*key).to_string(), value.clone()))
            .collect(),
    )
}

fn row(key: Value, value: Value) -> Value {
    table(&[("Key", key), ("Value", value)])
}

fn text(value: &str) -> Value {
    Value::String(value.into())
}

fn read(entries: &[(&str, Value)]) -> Result<Inventory, AuthoredFieldError> {
    let mut inventory = Inventory::default();
    inventory.acacia_deserialize_fields(&authored(entries))?;
    Ok(inventory)
}

fn mismatch_at(error: &AuthoredFieldError) -> &str {
    match error {
        AuthoredFieldError::TypeMismatch { field, .. } => field,
        other => panic!("expected a type mismatch, got {other:?}"),
    }
}

#[test]
fn maps_read_rows_and_sets_read_elements() {
    let inventory = read(&[
        (
            "counts",
            Value::Array(vec![
                row(text("arrows"), Value::Integer(20)),
                row(text("bolts"), Value::Integer(5)),
            ]),
        ),
        (
            "slots",
            Value::Array(vec![row(
                Value::Integer(3),
                table(&[("count", Value::Integer(2))]),
            )]),
        ),
        ("tags", Value::Array(vec![text("b"), text("a"), text("b")])),
        (
            "rarities",
            Value::Array(vec![text("Rare"), Value::Integer(0)]),
        ),
        (
            "cells",
            Value::Array(vec![row(
                table(&[("x", Value::Integer(1)), ("y", Value::Integer(2))]),
                text("door"),
            )]),
        ),
    ])
    .unwrap();
    assert_eq!(
        inventory.counts,
        BTreeMap::from([("arrows".into(), 20), ("bolts".into(), 5)])
    );
    // A struct value reads from its default, so the left-out member keeps it.
    assert_eq!(
        inventory.slots,
        HashMap::from([(
            3,
            Slot {
                count: 2,
                label: String::new(),
            }
        )])
    );
    assert_eq!(inventory.tags, HashSet::from(["a".into(), "b".into()]));
    assert_eq!(
        inventory.rarities,
        BTreeSet::from([Rarity::Common, Rarity::Rare])
    );
    assert_eq!(
        inventory.cells,
        BTreeMap::from([(Cell { x: 1, y: 2 }, "door".into())])
    );
}

#[test]
fn a_repeated_key_keeps_the_last_row() {
    let inventory = read(&[(
        "counts",
        Value::Array(vec![
            row(text("arrows"), Value::Integer(1)),
            row(text("arrows"), Value::Integer(9)),
        ]),
    )])
    .unwrap();
    assert_eq!(inventory.counts, BTreeMap::from([("arrows".into(), 9)]));
}

#[test]
fn a_former_field_key_still_reads_and_its_own_key_wins() {
    let stock = Value::Array(vec![row(text("old"), Value::Integer(1))]);
    let inventory = read(&[("stock", stock.clone())]).unwrap();
    assert_eq!(inventory.counts, BTreeMap::from([("old".into(), 1)]));
    let counts = Value::Array(vec![row(text("new"), Value::Integer(2))]);
    let inventory = read(&[("stock", stock), ("counts", counts)]).unwrap();
    assert_eq!(inventory.counts, BTreeMap::from([("new".into(), 2)]));
}

#[test]
fn a_bad_row_reports_its_slot() {
    let cases = [
        (("counts", text("x")), "counts"),
        (("counts", Value::Array(vec![text("x")])), "counts[0]"),
        (
            (
                "counts",
                Value::Array(vec![
                    row(text("a"), Value::Integer(1)),
                    table(&[("Key", text("b"))]),
                ]),
            ),
            "counts[1]",
        ),
        (
            (
                "counts",
                Value::Array(vec![table(&[
                    ("Key", text("a")),
                    ("Value", Value::Integer(1)),
                    ("Extra", Value::Integer(2)),
                ])]),
            ),
            "counts[0]",
        ),
        (
            ("counts", Value::Array(vec![row(text("a"), text("many"))])),
            "counts[0].Value",
        ),
        (
            (
                "slots",
                Value::Array(vec![row(
                    Value::Integer(1),
                    table(&[("count", Value::Boolean(true))]),
                )]),
            ),
            "slots[0].Value.count",
        ),
        (
            ("rarities", Value::Array(vec![text("Epic")])),
            "rarities[0]",
        ),
    ];
    for ((key, value), slot) in cases {
        let error = read(&[(key, value.clone())]).unwrap_err();
        assert_eq!(mismatch_at(&error), slot, "{value:?}: {error:?}");
    }
}

#[test]
fn capture_writes_rows_and_elements_in_set_order() {
    let inventory = Inventory {
        counts: BTreeMap::from([("b".into(), 2), ("a".into(), 1)]),
        slots: HashMap::from([
            (
                10,
                Slot {
                    count: 1,
                    label: "x".into(),
                },
            ),
            (2, Slot::default()),
        ]),
        tags: HashSet::from(["c".into(), "a".into(), "b".into()]),
        rarities: BTreeSet::from([Rarity::Rare, Rarity::Common]),
        ..Inventory::default()
    };
    let captured = inventory.acacia_capture_fields();
    let field = |name: &str| {
        &captured
            .iter()
            .find(|(key, _)| key == name)
            .unwrap_or_else(|| panic!("`{name}` is not captured"))
            .1
    };
    assert_eq!(
        field("counts"),
        &Value::Array(vec![
            row(text("a"), Value::Integer(1)),
            row(text("b"), Value::Integer(2)),
        ])
    );
    // Integer keys rank by value, whatever order the hash map holds them in.
    let slot_keys: Vec<&Value> = field("slots")
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row.as_table().unwrap().get("Key").unwrap())
        .collect();
    assert_eq!(slot_keys, [&Value::Integer(2), &Value::Integer(10)]);
    assert_eq!(
        field("tags"),
        &Value::Array(vec![text("a"), text("b"), text("c")])
    );
    assert_eq!(
        field("rarities"),
        &Value::Array(vec![text("Common"), text("Rare")])
    );

    let entries: Vec<(&str, Value)> = captured
        .iter()
        .map(|(key, value)| (key.as_str(), value.clone()))
        .collect();
    let copy = read(&entries).unwrap();
    assert_eq!(copy.counts, inventory.counts);
    assert_eq!(copy.slots, inventory.slots);
    assert_eq!(copy.tags, inventory.tags);
    assert_eq!(copy.rarities, inventory.rarities);
}

#[test]
fn the_manifest_marks_sets_and_dictionaries() {
    let manifest = acacia_script_rs::render_manifest_from_registry().unwrap();
    let script = manifest
        .scripts
        .iter()
        .find(|script| script.name == derived("Inventory"))
        .unwrap();
    let field = |name: &str| {
        script
            .fields
            .iter()
            .find(|field| field.name == name)
            .unwrap()
    };
    let shape = |name: &str| {
        let field = field(name);
        (field.kind.as_str(), field.container)
    };
    let roles = |name: &str| -> Vec<(String, String)> {
        field(name)
            .fields
            .iter()
            .map(|role| (role.name.clone(), role.kind.clone()))
            .collect()
    };

    assert_eq!(shape("counts"), ("table", FieldContainer::Dictionary));
    assert_eq!(
        roles("counts"),
        [
            ("Key".to_string(), "string".to_string()),
            ("Value".to_string(), "i32".to_string())
        ]
    );
    assert_eq!(field("counts").former_names, ["stock"]);
    assert_eq!(shape("slots"), ("table", FieldContainer::Dictionary));
    let slot = &field("slots").fields[1];
    let members: Vec<&str> = slot.fields.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(members, ["count", "label"]);
    assert_eq!(shape("tags"), ("string", FieldContainer::Set));
    assert_eq!(shape("rarities"), ("enum", FieldContainer::Set));
    assert_eq!(field("rarities").variants, ["Common", "Rare"]);
    assert_eq!(field("tags").default, Some(serde_json::json!([])));
    assert_eq!(field("counts").default, Some(serde_json::json!([])));
}

#[test]
fn a_dictionary_of_node_references_remaps_each_value() {
    let shape = ScriptReferenceFieldShape::Dictionary {
        key: None,
        value: Some(ScriptReferenceValueShape::Direct),
    };
    let registered = load().script_reference_fields().unwrap();
    let fields = registered.fields(&derived("Inventory")).unwrap();
    assert_eq!(fields.len(), 1);
    assert_eq!(
        (fields[0].name.as_str(), &fields[0].shape),
        ("doors", &shape)
    );

    let manifest = acacia_script_rs::render_manifest_from_registry().unwrap();
    let documented = acacia_script_rs::document_script_reference_fields(&manifest).unwrap();
    assert_eq!(documented.fields(&derived("Inventory")), Some(fields));
}

#[cfg(feature = "replication")]
#[test]
fn collections_map_to_dynamic_fields_and_round_trip_through_the_codec() {
    use acacia_ecs::World;
    use acacia_script_rs::register_script_components;
    use acacia_script_rs::replication::{
        capture_script_fields, prepare_script_fields, script_field_metadata,
    };
    use acacia_scripting_core::field_map::{
        DYNAMIC_TAG_AGGREGATE, DYNAMIC_TAG_STRING, DynamicFieldKind,
    };

    use super::id_of;

    let mut registry = load();
    let mut world = World::new();
    register_script_components(&mut world, &mut registry).unwrap();
    let entry = registry.get(id_of(&derived("Inventory"))).unwrap();
    let metadata = script_field_metadata(entry).unwrap();
    assert!(metadata.fields.is_empty());
    let dynamic = |name: &str| {
        metadata
            .dynamic_fields
            .iter()
            .find(|field| field.name == name)
            .unwrap()
    };
    let counts = dynamic("counts");
    assert_eq!(
        (counts.kind, counts.key_tag, counts.value_tag),
        (DynamicFieldKind::Dictionary, DYNAMIC_TAG_STRING, 1)
    );
    let slots = dynamic("slots");
    assert_eq!(
        (slots.kind, slots.key_tag, slots.value_tag),
        (DynamicFieldKind::Dictionary, 6, DYNAMIC_TAG_AGGREGATE)
    );
    let paths: Vec<(&str, u8)> = slots
        .value_layout
        .iter()
        .map(|leaf| (leaf.path.as_str(), leaf.tag))
        .collect();
    assert_eq!(paths, [("count", 1), ("label", DYNAMIC_TAG_STRING)]);
    let cells = dynamic("cells");
    assert_eq!(cells.key_tag, DYNAMIC_TAG_AGGREGATE);
    assert_eq!(cells.key_layout.len(), 2);
    let tags = dynamic("tags");
    assert_eq!(
        (tags.kind, tags.element_tag),
        (DynamicFieldKind::Set, DYNAMIC_TAG_STRING)
    );
    assert_eq!(dynamic("doors").value_tag, 18);

    let component = entry.component_type_id().unwrap();
    let entity = world.spawn();
    let inventory = Inventory {
        counts: BTreeMap::from([("a".into(), 1), ("b".into(), 2)]),
        slots: HashMap::from([(
            4,
            Slot {
                count: 3,
                label: "s".into(),
            },
        )]),
        tags: HashSet::from(["t".into(), "u".into()]),
        rarities: BTreeSet::from([Rarity::Rare]),
        cells: BTreeMap::from([(Cell { x: 1, y: -1 }, "c".into())]),
        doors: BTreeMap::new(),
    };
    world
        .add_boxed_component_by_id(entity, component, Box::new(inventory.clone()))
        .unwrap();
    let snapshot = capture_script_fields(&world, entity, entry, &metadata).unwrap();
    let staged = prepare_script_fields(&world, None, entry, &metadata, &snapshot).unwrap();
    let staged = staged.downcast_ref::<Inventory>().unwrap();
    assert_eq!(staged.counts, inventory.counts);
    assert_eq!(staged.slots, inventory.slots);
    assert_eq!(staged.tags, inventory.tags);
    assert_eq!(staged.rarities, inventory.rarities);
    assert_eq!(staged.cells, inventory.cells);
}
