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

    state
        .set_node_script_field(&node_id, SCRIPT, "Stats.hp", "60")
        .unwrap();
    let script = attached_script_table(&state, &node_id, SCRIPT);
    assert_eq!(
        script["Vitals"].as_table().unwrap(),
        &table(&[("Health", acacia_binary::Value::Integer(60))]),
        "every segment of a nested path may name a former field"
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

/// The graph reference script world with `target` once named `aim` and `targets` once named
/// `old_targets`, its node storing both under the former keys.
fn reference_world_with_former_keys() -> (EditorState, String, u64) {
    const OWNER: &str = "Game.OwnerScript";
    let (mut state, node_id, enemy_id, _) = graph_reference_script_state();
    let mut node = state.nodes.remove(0);
    let mut stored = node.scripts[OWNER].as_table().unwrap().clone();
    let target = stored.remove("target").unwrap();
    stored.insert("aim".to_string(), target);
    let targets = stored.remove("targets").unwrap();
    stored.insert("old_targets".to_string(), targets);
    node.scripts
        .insert(OWNER.to_string(), acacia_binary::Value::Table(stored));
    let layout = state
        .reference_owner_layouts
        .get_mut(&xxhash_rust::xxh64::xxh64(OWNER.as_bytes(), 0))
        .unwrap();
    for field in layout
        .fields
        .iter_mut()
        .filter(|field| field.name == "target")
    {
        field.former_names = vec!["aim".to_string()];
    }
    for field in layout
        .dynamic_fields
        .iter_mut()
        .filter(|field| field.name == "targets")
    {
        field.former_names = vec!["old_targets".to_string()];
    }
    let mut behavior = state.find_script_behavior(OWNER).unwrap().clone();
    for field in &mut behavior.descriptor.fields {
        match field.name.as_str() {
            "target" => field.former_names = vec!["aim".to_string()],
            "targets" => field.former_names = vec!["old_targets".to_string()],
            _ => {}
        }
    }
    state.set_script_behavior_manifest(vec![behavior], None);
    state.set_nodes(vec![node]);
    (state, node_id, enemy_id)
}

#[test]
fn a_script_reference_field_named_by_its_former_key_writes_the_current_key() {
    let (mut state, node_id, enemy_id) = reference_world_with_former_keys();

    state
        .set_node_script_reference_type(&node_id, "Game.OwnerScript", "aim", Some(enemy_id))
        .unwrap();
    let script = attached_script_table(&state, &node_id, "Game.OwnerScript");
    assert!(!script.contains_key("aim"));
    let rid = script["target"].as_integer().unwrap() as u64;
    assert_eq!(state.nodes[0].refs.get(rid).unwrap().type_id(), enemy_id);
}

#[test]
fn a_script_reference_collection_stored_under_its_former_key_keeps_its_elements() {
    let (mut state, node_id, _) = reference_world_with_former_keys();

    state
        .mutate_node_script_array(
            &node_id,
            "Game.OwnerScript",
            "targets",
            ComponentArrayOp::Insert,
        )
        .unwrap();
    let script = attached_script_table(&state, &node_id, "Game.OwnerScript");
    assert_eq!(script["targets"].as_array().unwrap().len(), 2);
    assert_eq!(script["target"].as_integer(), Some(3));
    assert!(!script.contains_key("old_targets"));
    assert!(!script.contains_key("aim"));

    state
        .mutate_node_script_array(
            &node_id,
            "Game.OwnerScript",
            "old_targets",
            ComponentArrayOp::Remove(0),
        )
        .unwrap();
    let script = attached_script_table(&state, &node_id, "Game.OwnerScript");
    assert_eq!(script["targets"].as_array().unwrap().len(), 1);
}

#[test]
fn instance_script_layers_under_former_keys_preview_and_save_under_the_current_key() {
    const MOVER: &str = "Game.Mover";
    let (mut state, root, member) = super::instance_script_fields::instance_state();
    let mut behavior = state.find_script_behavior(MOVER).unwrap().clone();
    for field in &mut behavior.descriptor.fields {
        if field.name == "speed" {
            field.former_names = vec!["pace".to_string()];
        }
    }
    state.set_script_behavior_manifest(vec![behavior], None);
    let mut node = state.nodes[0].clone();
    node.overrides = Some(
        toml::from_str(&format!(
            r#"
schema = 1
[scripts."{MOVER}"]
pace = 9.0
[nodes."{child}".scripts."{MOVER}"]
pace = 8.0
[[structural.added_nodes]]
id = "00000000-0000-0000-0000-000000000003"
name = "Added mover"
dimension = "general"
[structural.added_nodes.scripts."{MOVER}"]
pace = 4.0
"#,
            child = Uuid::from_u128(0x702),
        ))
        .unwrap(),
    );
    state.set_nodes(vec![node]);

    for (id, speed) in [(&root, 9.0), (&member, 8.0)] {
        let script = state
            .expanded_nodes()
            .iter()
            .find(|node| node.id == *id)
            .unwrap()
            .scripts[MOVER]
            .as_table()
            .unwrap();
        assert_eq!(script["speed"].as_float(), Some(speed));
        assert!(!script.contains_key("pace"));
    }

    let saved = state.to_node_file().unwrap();
    let overrides = saved.nodes[0].overrides.as_ref().unwrap();
    let speed_only = |speed: f64| table(&[("speed", acacia_binary::Value::Float(speed))]);
    assert_eq!(
        overrides["scripts"][MOVER].as_table().unwrap(),
        &speed_only(9.0)
    );
    assert_eq!(
        overrides["nodes"][Uuid::from_u128(0x702).to_string().as_str()]["scripts"][MOVER]
            .as_table()
            .unwrap(),
        &speed_only(8.0)
    );
    assert_eq!(
        overrides["structural"]["added_nodes"][0]["scripts"][MOVER]
            .as_table()
            .unwrap(),
        &speed_only(4.0)
    );
}

#[test]
fn a_node_storing_a_renamed_script_by_its_former_name_shows_it_and_saves_the_current_name() {
    const FORMER_SCRIPT: &str = "Game.OldRenamed";
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let node_id = Uuid::new_v4().to_string();
    let mut node = Node::new(node_id.clone(), "Player");
    node.scripts.insert(
        FORMER_SCRIPT.to_string(),
        acacia_binary::Value::Table(table(&[("OldLevel", acacia_binary::Value::Integer(7))])),
    );
    state.set_nodes(vec![node]);
    let mut behavior = script_behavior(SCRIPT);
    behavior.descriptor.fields = renamed_fields();
    behavior.former_names = vec![FORMER_SCRIPT.to_string()];
    state.set_script_behavior_manifest(vec![behavior], None);

    let node = state
        .expanded_nodes
        .iter()
        .find(|node| node.id == node_id)
        .unwrap();
    let rows = state.script_inspector_fields(node);
    let level = rows
        .iter()
        .find(|row| row.name == "Level")
        .expect("the former script name resolves to the renamed script's rows");
    assert_eq!(level.value, "7");
    assert!(
        !state
            .attachable_scripts(&node_id)
            .iter()
            .any(|i: &String| i == SCRIPT),
        "the script stored under its former name counts as attached"
    );

    state
        .set_node_script_field(&node_id, FORMER_SCRIPT, "Level", "8")
        .unwrap();
    let saved = state.to_node_file().unwrap();
    assert_eq!(
        saved.nodes[0]
            .scripts
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        [SCRIPT],
        "a save writes the script's current name"
    );
    assert_eq!(
        saved.nodes[0].scripts[SCRIPT]["Level"].as_integer(),
        Some(8)
    );
}
