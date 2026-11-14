use super::*;
use crate::field_map::dynamic_field::dictionary_row;
use crate::field_map::{DYNAMIC_TAG_I32, DynamicFieldDefault, FIELD_TAG_NODE_REF, FieldEntry};

fn entry() -> FieldBlobEntry {
    crate::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 1,
        layout_fingerprint: 0,
        blob_size: 8,
        blob_alignment: 4,
        fields: vec![FieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            type_tag: DYNAMIC_TAG_I32,
            ecs_offset: 0,
            name: "Stats.Count".into(),
        }],
        dynamic_fields: vec![DynamicFieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            kind: DynamicFieldKind::List,
            element_tag: DYNAMIC_TAG_AGGREGATE,
            key_tag: 0,
            value_tag: 0,
            name: "Targets".into(),
            element_layout: vec![AggregateLeaf {
                path: "Node.Id".into(),
                tag: FIELD_TAG_NODE_REF,
                former_names: Vec::new(),
            }],
            key_layout: vec![],
            value_layout: vec![],
        }],
        default_blob: vec![0; 8],
        dynamic_defaults: Vec::<DynamicFieldDefault>::new(),
    })
    .expect("seal canonical v1 field-map fixture")
}

#[test]
fn canonicalizes_nested_paths_and_preserves_unknowns() {
    let table: acacia_binary::Table = toml::from_str(
        r#"
            Unknown = 7
            [Stats]
            Count = 3
            [[Targets]]
            [Targets.Node]
            Id = "00000000-0000-0000-0000-000000000001"
        "#,
    )
    .unwrap();
    let normalized = canonicalize_authored_script_table(&table, &entry()).unwrap();
    assert_eq!(normalized["Stats.Count"].as_integer(), Some(3));
    assert_eq!(normalized["Unknown"].as_integer(), Some(7));
    assert!(!normalized.contains_key("Stats"));
    let target = normalized["Targets"].as_array().unwrap()[0]
        .as_table()
        .unwrap();
    assert!(target.contains_key("Node.Id"));
    assert!(!target.contains_key("Node"));
}

#[test]
fn rejects_equal_duplicate_occurrences_within_one_layer() {
    let mut table = acacia_binary::Table::new();
    table.insert("Stats.Count".into(), acacia_binary::Value::Integer(3));
    table.insert(
        "Stats".into(),
        acacia_binary::Value::Table(acacia_binary::Table::from_iter([(
            "Count".into(),
            acacia_binary::Value::Integer(3),
        )])),
    );
    assert!(
        canonicalize_authored_script_table(&table, &entry())
            .unwrap_err()
            .contains("literal and dotted-table")
    );
}

#[test]
fn canonicalizes_aggregate_dictionary_key_value_and_set_roles() {
    let layout = || {
        vec![AggregateLeaf {
            path: "New.Id".into(),
            tag: DYNAMIC_TAG_I32,
            former_names: Vec::new(),
        }]
    };
    let mut entry = entry();
    entry.fields.clear();
    entry.dynamic_fields = vec![
        DynamicFieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            kind: DynamicFieldKind::Dictionary,
            element_tag: 0,
            key_tag: DYNAMIC_TAG_AGGREGATE,
            value_tag: DYNAMIC_TAG_AGGREGATE,
            name: "Map".into(),
            element_layout: vec![],
            key_layout: layout(),
            value_layout: layout(),
        },
        DynamicFieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            kind: DynamicFieldKind::Set,
            element_tag: DYNAMIC_TAG_AGGREGATE,
            key_tag: 0,
            value_tag: 0,
            name: "Set".into(),
            element_layout: layout(),
            key_layout: vec![],
            value_layout: vec![],
        },
    ];
    let aggregate = |value| {
        acacia_binary::Value::Table(acacia_binary::Table::from_iter([(
            "New".into(),
            acacia_binary::Value::Table(acacia_binary::Table::from_iter([(
                "Id".into(),
                acacia_binary::Value::Integer(value),
            )])),
        )]))
    };
    let row = dictionary_row(aggregate(1), aggregate(2));
    let table = acacia_binary::Table::from_iter([
        ("Map".into(), acacia_binary::Value::Array(vec![row])),
        (
            "Set".into(),
            acacia_binary::Value::Array(vec![aggregate(3)]),
        ),
    ]);

    let normalized = canonicalize_authored_script_table(&table, &entry).unwrap();
    let row = normalized["Map"].as_array().unwrap()[0].as_table().unwrap();
    assert_eq!(row["Key"]["New.Id"].as_integer(), Some(1));
    assert_eq!(row["Value"]["New.Id"].as_integer(), Some(2));
    assert_eq!(
        normalized["Set"].as_array().unwrap()[0]["New.Id"].as_integer(),
        Some(3)
    );
}

fn renamed_entry() -> FieldBlobEntry {
    let mut entry = entry();
    entry.fields[0].name = "Vitals.Count".into();
    entry.fields[0].former_names = vec![
        "Vitals.Total".into(),
        "Stats.Count".into(),
        "Stats.Total".into(),
    ];
    entry.dynamic_fields[0].former_names = vec!["Aims".into()];
    crate::field_map::seal_script_layout_fingerprint(entry).expect("seal renamed fixture")
}

#[test]
fn reads_a_renamed_field_from_its_former_paths() {
    let table: acacia_binary::Table = toml::from_str(
        r#"
            Unknown = 7
            [Stats]
            Total = 3
            [[Aims]]
            [Aims.Node]
            Id = "00000000-0000-0000-0000-000000000001"
        "#,
    )
    .unwrap();
    let normalized = canonicalize_authored_script_table(&table, &renamed_entry()).unwrap();
    assert_eq!(normalized["Vitals.Count"].as_integer(), Some(3));
    assert_eq!(normalized["Unknown"].as_integer(), Some(7));
    assert!(!normalized.contains_key("Stats"));
    assert!(!normalized.contains_key("Aims"));
    let target = normalized["Targets"].as_array().unwrap()[0]
        .as_table()
        .unwrap();
    assert!(target.contains_key("Node.Id"));
}

#[test]
fn keeps_the_current_key_and_drops_former_ones_when_both_are_stored() {
    let table: acacia_binary::Table = toml::from_str(
        r#"
            "Stats.Count" = 1
            Aims = []
            [Vitals]
            Count = 2
            [Stats]
            Total = 3
            [[Targets]]
            [Targets.Node]
            Id = "00000000-0000-0000-0000-000000000001"
        "#,
    )
    .unwrap();
    let normalized = canonicalize_authored_script_table(&table, &renamed_entry()).unwrap();
    assert_eq!(normalized["Vitals.Count"].as_integer(), Some(2));
    assert_eq!(normalized["Targets"].as_array().map(Vec::len), Some(1));
    assert_eq!(
        normalized.keys().map(String::as_str).collect::<Vec<_>>(),
        ["Targets", "Vitals.Count"]
    );
}

#[test]
fn reads_a_renamed_aggregate_leaf_from_its_former_paths() {
    let mut entry = entry();
    entry.dynamic_fields[0].element_layout[0].former_names =
        vec!["Node.Guid".into(), "Target.Id".into()];
    let table: acacia_binary::Table = toml::from_str(
        r#"
            Targets = [
                { Target = { Id = "00000000-0000-0000-0000-000000000001" }, Extra = 1 },
                { "Node.Id" = "00000000-0000-0000-0000-000000000002", "Node.Guid" = "00000000-0000-0000-0000-000000000003" },
            ]
        "#,
    )
    .unwrap();
    let normalized = canonicalize_authored_script_table(&table, &entry).unwrap();
    let targets = normalized["Targets"].as_array().unwrap();
    let first = targets[0].as_table().unwrap();
    assert_eq!(
        first["Node.Id"].as_str(),
        Some("00000000-0000-0000-0000-000000000001")
    );
    assert_eq!(
        first.keys().map(String::as_str).collect::<Vec<_>>(),
        ["Extra", "Node.Id"]
    );
    let second = targets[1].as_table().unwrap();
    assert_eq!(
        second["Node.Id"].as_str(),
        Some("00000000-0000-0000-0000-000000000002"),
        "the current leaf key wins over a former one"
    );
    assert_eq!(
        second.keys().map(String::as_str).collect::<Vec<_>>(),
        ["Node.Id"]
    );
}
