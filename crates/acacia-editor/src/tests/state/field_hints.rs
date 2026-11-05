//! The Inspector rows of fields whose descriptors carry inspector
//! attributes, for a component and a script alike.

use super::*;
use acacia_api_desc::FieldAttribute;

/// A field named `name` carrying `attributes` as a C# field attribute or a
/// Rust `#[field(..)]` argument lowers them.
fn field(name: &str, ty: FieldType, attributes: &[(&str, serde_json::Value)]) -> FieldDescriptor {
    let mut field = acacia_api_desc::field_descriptor!(name, name.to_uppercase(), ty);
    field.attributes = attributes
        .iter()
        .map(|(name, arguments)| FieldAttribute {
            name: (*name).to_string(),
            arguments: arguments.clone(),
        })
        .collect();
    field
}

/// The owners `hinted_state` attaches, each with the same fields.
const OWNERS: [&str; 2] = ["Health", "Game.Mover"];

/// A state whose selected node carries the `Health` component and the
/// `Game.Mover` script, each declaring `fields`.
fn hinted_state(fields: Vec<FieldDescriptor>) -> EditorState {
    let mut descriptor = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("acacia.test.Health").unwrap(),
        "Health",
        "Health",
        ComponentCategory::Custom("test".to_string()),
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    descriptor.fields.clone_from(&fields);
    let mut manifest = DescriptorManifest::new();
    manifest.components.push(descriptor);
    let mut mover = ScriptBehaviorEntry::managed(
        "Game.Mover",
        "Mover",
        1,
        0,
        crate::state::ScriptDimension::General,
    )
    .unwrap();
    mover.descriptor.fields = fields;
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    state.set_component_manifest(manifest);
    state.set_script_behavior_manifest(vec![mover], None);
    let id = Uuid::from_u128(0x7).to_string();
    let mut node = Node::new(&id, "Hinted");
    for (owner, tables) in [
        ("Health", &mut node.components),
        ("Game.Mover", &mut node.scripts),
    ] {
        tables.insert(
            owner.to_string(),
            acacia_binary::Value::Table(acacia_binary::Table::new()),
        );
    }
    state.set_nodes(vec![node]);
    state.select_node(&id);
    state
}

/// The rows `owner`'s fields show, in order.
fn rows(state: &EditorState, owner: &str) -> Vec<InspectorField> {
    state
        .snapshot()
        .inspector_fields
        .into_iter()
        .filter(|row| row.component == owner && !row.field_key.is_empty())
        .collect()
}

fn labels(state: &EditorState, owner: &str) -> Vec<String> {
    rows(state, owner).into_iter().map(|row| row.name).collect()
}

/// `InspectorName` replaces a field's label; an empty one keeps it.
#[test]
fn inspector_name_labels_the_row() {
    let state = hinted_state(vec![
        field(
            "hp",
            FieldType::I64,
            &[(
                "InspectorName",
                serde_json::json!({ "displayName": "Hit Points" }),
            )],
        ),
        field(
            "speed",
            FieldType::F32,
            &[("InspectorName", serde_json::json!({ "displayName": "" }))],
        ),
        field("armor", FieldType::F32, &[]),
    ]);
    for owner in OWNERS {
        assert_eq!(
            labels(&state, owner),
            ["Hit Points", "SPEED", "ARMOR"],
            "{owner}"
        );
    }
}

/// `InspectorOrder` sorts a field's row among its owner's rows, lowest first;
/// a field without one sits at 0 and ties keep declaration order.
#[test]
fn inspector_order_sorts_the_rows() {
    let order = |order: i64| [("InspectorOrder", serde_json::json!({ "order": order }))];
    let state = hinted_state(vec![
        field("late", FieldType::F32, &order(5)),
        field("plain", FieldType::F32, &[]),
        field("early", FieldType::F32, &order(-1)),
        field("tied", FieldType::F32, &order(0)),
    ]);
    for owner in OWNERS {
        assert_eq!(
            labels(&state, owner),
            ["EARLY", "PLAIN", "TIED", "LATE"],
            "{owner}"
        );
    }
}

/// `Tooltip` gives a field's row the words its label explains it with; a
/// field without one gives none.
#[test]
fn tooltip_rides_the_row() {
    let state = hinted_state(vec![
        field(
            "hp",
            FieldType::I64,
            &[("Tooltip", serde_json::json!({ "text": "Health left" }))],
        ),
        field("speed", FieldType::F32, &[]),
    ]);
    for owner in OWNERS {
        let tooltips = rows(&state, owner)
            .into_iter()
            .map(|row| row.hints.tooltip)
            .collect::<Vec<_>>();
        assert_eq!(tooltips, ["Health left", ""], "{owner}");
    }
}

/// `Range` bounds a number field's rows and clamps a value set outside it;
/// an integer field clamps to the whole numbers inside it.
#[test]
fn range_bounds_the_row_and_clamps_its_values() {
    let range = |min: f64, max: f64| [("Range", serde_json::json!({ "min": min, "max": max }))];
    let mut state = hinted_state(vec![
        field("hp", FieldType::I64, &range(0.5, 100.5)),
        field("speed", FieldType::F32, &range(0.5, 2.5)),
        field("title", FieldType::String, &range(0.0, 1.0)),
    ]);
    let bounds = |min, max, whole| Some(FieldRange { min, max, whole });
    for owner in OWNERS {
        let ranges = rows(&state, owner)
            .into_iter()
            .map(|row| row.hints.range)
            .collect::<Vec<_>>();
        assert_eq!(
            ranges,
            [bounds(0.5, 100.5, true), bounds(0.5, 2.5, false), None],
            "{owner}"
        );
    }
    let id = Uuid::from_u128(0x7).to_string();
    for (field, value, clamped) in [
        ("hp", "150", acacia_binary::Value::Integer(100)),
        ("hp", "-4", acacia_binary::Value::Integer(1)),
        ("speed", "-3", acacia_binary::Value::Float(0.5)),
        ("speed", "1.25", acacia_binary::Value::Float(1.25)),
    ] {
        state
            .set_node_component_field(&id, "Health", field, value)
            .unwrap();
        state
            .set_node_script_field(&id, "Game.Mover", field, value)
            .unwrap();
        let node = &state.nodes[0];
        assert_eq!(node.components["Health"][field], clamped, "Health {value}");
        assert_eq!(node.scripts["Game.Mover"][field], clamped, "Mover {value}");
    }
}

/// `Range` on an array of numbers bounds each element's row and clamps a
/// value set on an element, as Unity's `Range` does for each element.
#[test]
fn range_on_an_array_bounds_and_clamps_its_elements() {
    let range = |min: f64, max: f64| [("Range", serde_json::json!({ "min": min, "max": max }))];
    let array = |element| FieldType::Array {
        element: Box::new(element),
    };
    let mut state = hinted_state(vec![
        field("weights", array(FieldType::F32), &range(0.0, 1.0)),
        field("counts", array(FieldType::I64), &range(0.0, 10.0)),
    ]);
    let id = Uuid::from_u128(0x7).to_string();
    let mut node = state.nodes[0].clone();
    let values = |values: Vec<acacia_binary::Value>| acacia_binary::Value::Array(values);
    for tables in [&mut node.components, &mut node.scripts] {
        for table in tables.values_mut() {
            let table = table.as_table_mut().unwrap();
            table.insert(
                "weights".into(),
                values(vec![acacia_binary::Value::Float(0.5); 2]),
            );
            table.insert(
                "counts".into(),
                values(vec![acacia_binary::Value::Integer(3)]),
            );
        }
    }
    state.set_nodes(vec![node]);
    state.select_node(&id);
    let bounds = |min, max, whole| Some(FieldRange { min, max, whole });
    for owner in OWNERS {
        let elements = rows(&state, owner)
            .into_iter()
            .filter(|row| row.array_index >= 0)
            .map(|row| (row.field_key, row.hints.range))
            .collect::<Vec<_>>();
        assert_eq!(
            elements,
            [
                ("weights[0]".to_string(), bounds(0.0, 1.0, false)),
                ("weights[1]".to_string(), bounds(0.0, 1.0, false)),
                ("counts[0]".to_string(), bounds(0.0, 10.0, true)),
            ],
            "{owner}"
        );
    }
    for (field, value, clamped) in [
        ("weights[1]", "4", acacia_binary::Value::Float(1.0)),
        ("counts[0]", "-3", acacia_binary::Value::Integer(0)),
    ] {
        state
            .set_node_component_field(&id, "Health", field, value)
            .unwrap();
        state
            .set_node_script_field(&id, "Game.Mover", field, value)
            .unwrap();
        let (root, index) = field.trim_end_matches(']').split_once('[').unwrap();
        let index = index.parse::<usize>().unwrap();
        let node = &state.nodes[0];
        for stored in [&node.components["Health"], &node.scripts["Game.Mover"]] {
            assert_eq!(stored[root].as_array().unwrap()[index], clamped, "{field}");
        }
    }
}

/// The rows of `owner`'s fields and foldouts its section shows, a foldout
/// header named in brackets.
fn shown(state: &EditorState, owner: &str) -> Vec<String> {
    section_rows(state, owner)
        .into_iter()
        .skip(1)
        .filter(|row| row.editor_kind == "group-header" || !row.field_key.is_empty())
        .map(|row| match row.editor_kind.as_str() {
            "group-header" => format!("[{}]", row.group),
            _ => row.name,
        })
        .collect()
}

fn section_rows(
    state: &EditorState,
    owner: &str,
) -> Vec<crate::presentation::inspector::InspectorRow> {
    let snapshot = state.snapshot();
    let options = crate::presentation::inspector::InspectorOptions::from_snapshot(&snapshot);
    snapshot
        .inspector_sections
        .iter()
        .filter(|section| section.component == owner)
        .flat_map(|section| {
            crate::presentation::inspector::inspector_section_rows(section, &options)
        })
        .collect()
}

/// `Group` opens a foldout over its field's row and those after it, which
/// `EndGroup` closes after its own row and the next `Group` closes before
/// its own; collapsing the foldout leaves its header alone.
#[test]
fn group_folds_its_rows_under_a_header() {
    let group = |label: &str| [("Group", serde_json::json!({ "label": label }))];
    let mut state = hinted_state(vec![
        field("hp", FieldType::I64, &[]),
        field("speed", FieldType::F32, &group("Motion")),
        field(
            "drag",
            FieldType::F32,
            &[("EndGroup", serde_json::Value::Null)],
        ),
        field("armor", FieldType::F32, &[]),
        field("tint", FieldType::F32, &group("Look")),
        field("glow", FieldType::F32, &group("Glow")),
    ]);
    let open = [
        "HP", "[Motion]", "SPEED", "DRAG", "ARMOR", "[Look]", "TINT", "[Glow]", "GLOW",
    ];
    for owner in OWNERS {
        let foldouts = rows(&state, owner)
            .into_iter()
            .map(|row| row.hints.foldout.join("/"))
            .collect::<Vec<_>>();
        assert_eq!(
            foldouts,
            ["", "Motion", "Motion", "", "Look", "Glow"],
            "{owner}"
        );
        assert_eq!(shown(&state, owner), open, "{owner}");
    }
    let motion = section_rows(&state, "Health")
        .into_iter()
        .find(|row| row.editor_kind == "group-header" && row.group == "Motion")
        .unwrap();
    assert!(!motion.collapsed);
    state.toggle_section_fold(&motion.field_key);
    assert_eq!(
        shown(&state, "Health"),
        [
            "HP", "[Motion]", "ARMOR", "[Look]", "TINT", "[Glow]", "GLOW"
        ]
    );
    assert!(
        section_rows(&state, "Health")
            .iter()
            .any(|row| row.editor_kind == "group-header" && row.collapsed)
    );
    assert_eq!(shown(&state, "Game.Mover"), open);
    state.toggle_section_fold(&motion.field_key);
    assert_eq!(shown(&state, "Health"), open);
}

/// A `Group` inside a nested table opens a foldout within the foldout the
/// table sits in, which holds the table's fields after it until the table
/// ends; collapsing either foldout hides the rows under it, and the inner
/// header with the outer one's rows.
#[test]
fn a_group_inside_a_table_folds_under_the_tables_foldout() {
    let group = |label: &str| ("Group", serde_json::json!({ "label": label }));
    let limits = FieldType::Table {
        fields: vec![
            field("low", FieldType::F32, &[]),
            field("high", FieldType::F32, &[group("Upper")]),
            field("cap", FieldType::F32, &[]),
        ],
    };
    let mut state = hinted_state(vec![
        field("hp", FieldType::I64, &[]),
        field(
            "limits",
            limits,
            &[group("Bounds"), ("EndGroup", serde_json::Value::Null)],
        ),
        field("armor", FieldType::F32, &[]),
    ]);
    let foldouts = rows(&state, "Health")
        .into_iter()
        .map(|row| row.hints.foldout.join("/"))
        .collect::<Vec<_>>();
    assert_eq!(foldouts, ["", "Bounds", "Bounds/Upper", "Bounds/Upper", ""]);
    let open = ["HP", "[Bounds]", "LOW", "[Upper]", "HIGH", "CAP", "ARMOR"];
    assert_eq!(shown(&state, "Health"), open);
    let header = |state: &EditorState, label: &str| {
        section_rows(state, "Health")
            .into_iter()
            .find(|row| row.editor_kind == "group-header" && row.group == label)
            .unwrap()
    };
    let (bounds, upper) = (header(&state, "Bounds"), header(&state, "Upper"));
    assert_ne!(bounds.field_key, upper.field_key);
    state.toggle_section_fold(&upper.field_key);
    assert!(header(&state, "Upper").collapsed);
    assert!(!header(&state, "Bounds").collapsed);
    assert_eq!(
        shown(&state, "Health"),
        ["HP", "[Bounds]", "LOW", "[Upper]", "ARMOR"]
    );
    state.toggle_section_fold(&bounds.field_key);
    assert_eq!(shown(&state, "Health"), ["HP", "[Bounds]", "ARMOR"]);
    state.toggle_section_fold(&upper.field_key);
    assert_eq!(shown(&state, "Health"), ["HP", "[Bounds]", "ARMOR"]);
    state.toggle_section_fold(&bounds.field_key);
    assert_eq!(shown(&state, "Health"), open);
}

/// A number row carries the number it holds at full precision beside the
/// text it shows, which rounds a float to three places, so its slider sits
/// where the value does: a field, an array element and a nested table's
/// field alike.
#[test]
fn a_number_row_carries_its_raw_value() {
    let range = |min: f64, max: f64| [("Range", serde_json::json!({ "min": min, "max": max }))];
    let mut state = hinted_state(vec![
        field("speed", FieldType::F32, &range(0.0, 0.001)),
        field("hp", FieldType::I64, &range(0.0, 10.0)),
        field(
            "weights",
            FieldType::Array {
                element: Box::new(FieldType::F32),
            },
            &range(0.0, 0.001),
        ),
        field("title", FieldType::String, &[]),
        field(
            "limits",
            FieldType::Table {
                fields: vec![field("low", FieldType::F32, &range(0.0, 0.001))],
            },
            &[],
        ),
    ]);
    let id = Uuid::from_u128(0x7).to_string();
    let mut node = state.nodes[0].clone();
    for tables in [&mut node.components, &mut node.scripts] {
        for table in tables.values_mut() {
            let table = table.as_table_mut().unwrap();
            table.insert("speed".into(), acacia_binary::Value::Float(0.0004));
            table.insert("hp".into(), acacia_binary::Value::Integer(7));
            table.insert(
                "weights".into(),
                acacia_binary::Value::Array(vec![acacia_binary::Value::Float(0.0002)]),
            );
            table.insert("title".into(), acacia_binary::Value::String("Hi".into()));
            let mut limits = acacia_binary::Table::new();
            limits.insert("low".into(), acacia_binary::Value::Float(0.0006));
            table.insert("limits".into(), acacia_binary::Value::Table(limits));
        }
    }
    state.set_nodes(vec![node]);
    state.select_node(&id);
    let raw = |owner: &str| {
        section_rows(&state, owner)
            .into_iter()
            .filter(|row| !row.field_key.is_empty() && row.editor_kind != "section-header")
            .map(|row| (row.field_key, row.value, row.raw_value))
            .collect::<Vec<_>>()
    };
    let row =
        |key: &str, value: &str, raw: &str| (key.to_owned(), value.to_owned(), raw.to_owned());
    assert_eq!(
        raw("Health"),
        [
            row("speed", "0.000", "0.0004"),
            row("hp", "7", "7"),
            row("weights", "1", ""),
            row("weights[0]", "0.000", "0.0002"),
            row("title", "Hi", ""),
            row("limits.low", "0.001", "0.0006"),
        ]
    );
    assert_eq!(
        raw("Game.Mover")[..4],
        [
            row("speed", "0.000", "0.0004"),
            row("hp", "7", "7"),
            row("weights", "1", ""),
            row("weights[0]", "0.000", "0.0002"),
        ]
    );
}
