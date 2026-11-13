use super::*;
use crate::state::script_field_defaults::normalize_script_table;

const SCRIPT: &str = "Game.Renamed";

fn renamed(name: &str, ty: FieldType, former: &[&str]) -> FieldDescriptor {
    let mut field = acacia_api_desc::field_descriptor!(name, name, ty);
    field.former_names = former.iter().map(|name| (*name).to_string()).collect();
    field
}

fn renamed_fields() -> Vec<FieldDescriptor> {
    vec![
        renamed("Level", FieldType::I32, &["OldLevel"]),
        renamed("Score", FieldType::I32, &["OldScore"]),
        renamed(
            "Vitals",
            FieldType::Table {
                fields: vec![renamed("Health", FieldType::I32, &["hp"])],
            },
            &["Stats"],
        ),
    ]
}

fn table(entries: &[(&str, acacia_binary::Value)]) -> acacia_binary::Table {
    entries
        .iter()
        .map(|(key, value)| ((*key).to_string(), value.clone()))
        .collect()
}

/// A world whose one node stores the renamed script under its former keys.
fn world_with_former_keys() -> (EditorState, String) {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let node_id = Uuid::new_v4().to_string();
    let mut node = Node::new(node_id.clone(), "Player");
    node.scripts.insert(
        SCRIPT.to_string(),
        acacia_binary::Value::Table(table(&[
            ("OldLevel", acacia_binary::Value::Integer(7)),
            ("Score", acacia_binary::Value::Integer(3)),
            ("OldScore", acacia_binary::Value::Integer(99)),
            (
                "Stats",
                acacia_binary::Value::Table(table(&[("hp", acacia_binary::Value::Integer(42))])),
            ),
        ])),
    );
    state.set_nodes(vec![node]);
    let mut behavior = script_behavior(SCRIPT);
    behavior.descriptor.fields = renamed_fields();
    state.set_script_behavior_manifest(vec![behavior], None);
    (state, node_id)
}

#[test]
fn a_saved_scene_holds_only_the_current_keys_of_renamed_script_fields() {
    let (state, node_id) = world_with_former_keys();

    let node = state
        .expanded_nodes
        .iter()
        .find(|node| node.id == node_id)
        .unwrap();
    let rows = state.script_inspector_fields(node);
    let level = rows
        .iter()
        .find(|row| row.name == "Level")
        .expect("Level row");
    assert_eq!(level.value, "7", "the inspector reads the former key");

    let saved = state.to_node_file().unwrap();
    let script = saved.nodes[0].scripts[SCRIPT].as_table().unwrap();
    let mut keys = script.keys().map(String::as_str).collect::<Vec<_>>();
    keys.sort_unstable();
    assert_eq!(keys, ["Level", "Score", "Vitals"]);
    assert_eq!(script["Level"].as_integer(), Some(7));
    assert_eq!(
        script["Score"].as_integer(),
        Some(3),
        "the current key wins over a former one"
    );
    assert_eq!(
        script["Vitals"].as_table().unwrap(),
        &table(&[("Health", acacia_binary::Value::Integer(42))])
    );
}

#[test]
fn editing_a_renamed_script_field_writes_the_current_key() {
    let (mut state, node_id) = world_with_former_keys();

    assert_eq!(
        state.script_field_type(SCRIPT, "OldLevel").unwrap(),
        FieldType::I32
    );
    state
        .set_node_script_field(&node_id, SCRIPT, "OldLevel", "8")
        .unwrap();
    let script = attached_script_table(&state, &node_id, SCRIPT);
    assert_eq!(script.get("Level"), Some(&acacia_binary::Value::Integer(8)));
    assert!(!script.contains_key("OldLevel"));
    assert!(!script.contains_key("OldScore"));
    assert!(!script.contains_key("Stats"));

    state
        .set_node_script_field(&node_id, SCRIPT, "Vitals.Health", "50")
        .unwrap();
    let script = attached_script_table(&state, &node_id, SCRIPT);
    assert_eq!(
        script["Vitals"].as_table().unwrap(),
        &table(&[("Health", acacia_binary::Value::Integer(50))])
    );
}

#[test]
fn instance_normalization_matches_former_keys_against_the_source() {
    let fields = renamed_fields();

    let mut edited = table(&[("OldLevel", acacia_binary::Value::Integer(5))]);
    normalize_script_table(
        &mut edited,
        &table(&[("Level", acacia_binary::Value::Integer(5))]),
        &fields,
    );
    assert_eq!(
        edited,
        table(&[("Level", acacia_binary::Value::Integer(5))])
    );

    let mut edited = table(&[("Level", acacia_binary::Value::Integer(0))]);
    normalize_script_table(
        &mut edited,
        &table(&[("OldLevel", acacia_binary::Value::Integer(5))]),
        &fields,
    );
    assert_eq!(
        edited,
        table(&[("Level", acacia_binary::Value::Integer(0))]),
        "an override back to the default differs from a source stored under the former key"
    );
}
