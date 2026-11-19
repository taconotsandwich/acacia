//! A managed enum script field holds its member's value. These walk one from
//! the descriptor the source generator writes, through attach and the
//! inspector, into the encoders that entering Play uses.

use super::*;
use acacia_binary::Value;
use acacia_scripting_core::field_map::{DYNAMIC_TAG_I32, try_apply_value_table_to_blob};

const MOVER: &str = "Game.Mover";
const I32_TAG: u8 = 1;
const U64_TAG: u8 = 7;

/// The type as the generator writes it: values neither sequential nor all
/// positive, and none of them zero.
fn mode_type() -> FieldType {
    serde_json::from_value(serde_json::json!({
        "kind": "enum",
        "variants": ["Idle", "Run", "Back"],
        "values": [1, 5, -3],
    }))
    .expect("the generated enum type parses")
}

fn attached_mover(field: FieldDescriptor) -> (EditorState, String) {
    let (mut state, node_id) = world_with_field_script(MOVER, vec![field]);
    state.attach_script_to_node(&node_id, MOVER).unwrap();
    (state, node_id)
}

fn stored(state: &EditorState, node_id: &str, field: &str) -> Value {
    attached_script_table(state, node_id, MOVER)
        .get(field)
        .cloned()
        .unwrap_or_else(|| panic!("{field} is stored"))
}

/// The bytes the fixed-field encoder writes for what the script table holds.
fn encoded(
    state: &EditorState,
    node_id: &str,
    field: &str,
    type_tag: u8,
    size: usize,
) -> Result<Vec<u8>, String> {
    let fields = [FieldEntry {
        replication: Default::default(),
        type_tag,
        ecs_offset: 0,
        name: field.to_owned(),
        former_names: Vec::new(),
    }];
    let mut blob = vec![0; size];
    let table = attached_script_table(state, node_id, MOVER);
    try_apply_value_table_to_blob(&table, &fields, &mut blob)?;
    Ok(blob)
}

fn row(state: &EditorState, node_id: &str, key: &str) -> crate::state::InspectorField {
    let node = state
        .expanded_nodes
        .iter()
        .find(|node| node.id == node_id)
        .unwrap();
    state
        .script_inspector_fields(node)
        .into_iter()
        .find(|row| row.field_key == key)
        .unwrap_or_else(|| panic!("missing {key} row"))
}

fn dynamic_entry(kind: DynamicFieldKind, name: &str) -> DynamicFieldEntry {
    let dictionary = matches!(kind, DynamicFieldKind::Dictionary);
    DynamicFieldEntry {
        replication: Default::default(),
        kind,
        element_tag: if dictionary { 0 } else { DYNAMIC_TAG_I32 },
        key_tag: if dictionary { DYNAMIC_TAG_I32 } else { 0 },
        value_tag: if dictionary { DYNAMIC_TAG_I32 } else { 0 },
        name: name.to_owned(),
        former_names: Vec::new(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
    }
}

#[test]
fn a_default_past_the_first_member_is_seeded_and_a_pick_is_undone() {
    let (mut state, node_id) = attached_mover(field_with_default("mode", mode_type(), 5));
    assert_eq!(
        encoded(&state, &node_id, "mode", I32_TAG, 4).unwrap(),
        5i32.to_le_bytes()
    );
    assert_eq!(row(&state, &node_id, "mode").value, "Run");
    assert_eq!(row(&state, &node_id, "mode").editor_kind, "enum");

    state
        .set_node_script_field(&node_id, MOVER, "mode", "Back")
        .unwrap();
    assert_eq!(
        encoded(&state, &node_id, "mode", I32_TAG, 4).unwrap(),
        (-3i32).to_le_bytes()
    );
    assert_eq!(row(&state, &node_id, "mode").value, "Back");

    assert!(state.undo().is_some());
    assert_eq!(stored(&state, &node_id, "mode"), Value::Integer(5));
    assert_eq!(row(&state, &node_id, "mode").value, "Run");
}

/// A field's zero where the enum has no zero member, or a combined `[Flags]`
/// value, is a value no member names. It reaches the encoder as it is and its
/// row shows it. Only a member can be chosen, so a typed number is refused.
#[test]
fn a_value_no_member_names_reaches_the_encoder_and_cannot_be_typed() {
    for unnamed in [0, 6] {
        let (mut state, node_id) = attached_mover(field_with_default("mode", mode_type(), unnamed));
        assert_eq!(
            encoded(&state, &node_id, "mode", I32_TAG, 4).unwrap(),
            (unnamed as i32).to_le_bytes()
        );
        let shown = row(&state, &node_id, "mode");
        assert_eq!(shown.value, unnamed.to_string());
        assert_eq!(shown.enum_variants, ["Idle", "Run", "Back"]);

        let refused = state
            .set_node_script_field(&node_id, MOVER, "mode", "5")
            .unwrap_err()
            .to_string();
        assert!(refused.contains("Idle, Run, Back"), "{refused}");
        assert_eq!(stored(&state, &node_id, "mode"), Value::Integer(unnamed));

        state
            .set_node_script_field(&node_id, MOVER, "mode", "Run")
            .unwrap();
        assert_eq!(stored(&state, &node_id, "mode"), Value::Integer(5));
        assert!(state.undo().is_some());
        assert_eq!(row(&state, &node_id, "mode").value, unnamed.to_string());
    }
}

#[test]
fn a_value_past_i64_max_is_the_text_the_u64_encoder_takes() {
    let wide: FieldType = serde_json::from_value(serde_json::json!({
        "kind": "enum",
        "variants": ["Low", "Top"],
        "values": [0, "18446744073709551615"],
    }))
    .unwrap();
    let (mut state, node_id) =
        attached_mover(field_with_default("mode", wide, "18446744073709551615"));
    assert_eq!(
        encoded(&state, &node_id, "mode", U64_TAG, 8).unwrap(),
        u64::MAX.to_le_bytes()
    );
    assert_eq!(row(&state, &node_id, "mode").value, "Top");

    state
        .set_node_script_field(&node_id, MOVER, "mode", "Low")
        .unwrap();
    assert_eq!(
        encoded(&state, &node_id, "mode", U64_TAG, 8).unwrap(),
        0u64.to_le_bytes()
    );
    state
        .set_node_script_field(&node_id, MOVER, "mode", "Top")
        .unwrap();
    assert_eq!(
        encoded(&state, &node_id, "mode", U64_TAG, 8).unwrap(),
        u64::MAX.to_le_bytes()
    );
    assert_eq!(row(&state, &node_id, "mode").value, "Top");
}

#[test]
fn array_elements_hold_values_the_dynamic_encoder_takes() {
    let (mut state, node_id) = attached_mover(field_with_default(
        "modes",
        FieldType::Array {
            element: Box::new(mode_type()),
        },
        serde_json::json!([1, 5]),
    ));
    assert_eq!(row(&state, &node_id, "modes[1]").value, "Run");
    assert_eq!(row(&state, &node_id, "modes[1]").editor_kind, "enum");

    state
        .set_node_script_field(&node_id, MOVER, "modes[1]", "Back")
        .unwrap();
    state
        .mutate_node_script_array(&node_id, MOVER, "modes", ComponentArrayOp::Insert)
        .unwrap();

    let modes = stored(&state, &node_id, "modes");
    assert_eq!(
        modes,
        Value::Array(vec![
            Value::Integer(1),
            Value::Integer(-3),
            Value::Integer(1),
        ])
    );
    let entry = dynamic_entry(DynamicFieldKind::List, "modes");
    let bytes = dynamic_value_to_binary(&modes, &entry).expect("values encode");
    assert_eq!(dynamic_binary_to_value(&bytes, &entry), Some(modes));
}

/// The generator writes a dictionary as an array of `Key` and `Value` rows.
#[test]
fn a_dictionary_key_holds_the_value_the_dynamic_encoder_takes() {
    let visible = |name: &str, ty: FieldType| acacia_api_desc::field_descriptor!(name, name, ty);
    let (mut state, node_id) = attached_mover(acacia_api_desc::field_descriptor!(
        "counts",
        "counts",
        FieldType::Array {
            element: Box::new(FieldType::Table {
                fields: vec![
                    visible("Key", mode_type()),
                    visible("Value", FieldType::I32)
                ],
            }),
        }
    ));
    state
        .mutate_node_script_array(&node_id, MOVER, "counts", ComponentArrayOp::Insert)
        .unwrap();
    state
        .set_node_script_field(&node_id, MOVER, "counts[0].Key", "Back")
        .unwrap();

    let counts = stored(&state, &node_id, "counts");
    let entry = dynamic_entry(DynamicFieldKind::Dictionary, "counts");
    let bytes = dynamic_value_to_binary(&counts, &entry).expect("a value key encodes");
    let restored = dynamic_binary_to_value(&bytes, &entry).unwrap();
    assert_eq!(
        restored.as_array().unwrap()[0]
            .as_table()
            .unwrap()
            .get("Key"),
        Some(&Value::Integer(-3))
    );
}

#[test]
fn a_field_of_a_nested_table_holds_its_value() {
    let (mut state, node_id) = attached_mover(field_with_default(
        "gait",
        FieldType::Table {
            fields: vec![field_with_default("mode", mode_type(), 5)],
        },
        serde_json::json!({"mode": 5}),
    ));
    assert_eq!(
        encoded(&state, &node_id, "gait.mode", I32_TAG, 4).unwrap(),
        5i32.to_le_bytes()
    );
    assert_eq!(row(&state, &node_id, "gait.mode").value, "Run");

    state
        .set_node_script_field(&node_id, MOVER, "gait.mode", "Back")
        .unwrap();
    assert_eq!(
        encoded(&state, &node_id, "gait.mode", I32_TAG, 4).unwrap(),
        (-3i32).to_le_bytes()
    );
    assert_eq!(row(&state, &node_id, "gait.mode").value, "Back");
}

/// A world saved before enums held values is refused on the way into Play, and
/// the row still shows the name, so picking it again mends the field.
#[test]
fn a_world_holding_a_name_is_refused_and_a_new_pick_mends_it() {
    let (mut state, node_id) =
        world_with_field_script(MOVER, vec![field_with_default("mode", mode_type(), 5)]);
    let mut node = Node::new(node_id.clone(), "Player");
    node.scripts.insert(
        MOVER.to_string(),
        Value::Table(acacia_binary::Table::from_iter([(
            "mode".to_string(),
            Value::String("Run".to_string()),
        )])),
    );
    state.set_nodes(vec![node]);

    let error = encoded(&state, &node_id, "mode", I32_TAG, 4).unwrap_err();
    assert!(error.contains("field mode must be an i32"), "{error}");
    assert_eq!(row(&state, &node_id, "mode").value, "Run");

    state
        .set_node_script_field(&node_id, MOVER, "mode", "Run")
        .unwrap();
    assert_eq!(stored(&state, &node_id, "mode"), Value::Integer(5));
    assert_eq!(
        encoded(&state, &node_id, "mode", I32_TAG, 4).unwrap(),
        5i32.to_le_bytes()
    );
}
