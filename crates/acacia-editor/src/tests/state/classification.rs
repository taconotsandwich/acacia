use super::*;
use crate::state::{EditorState, Node};
use acacia_api_desc::{
    ComponentCategory, ComponentClassification, ComponentDimension, DescriptorKey, FieldType,
};
use acacia_app::{AuthoringSettingsProvider, CollisionSettings, TagSettings};

fn state() -> (tempfile::TempDir, EditorState) {
    let temp = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(temp.path().join("settings/project")).unwrap();
    std::fs::create_dir_all(temp.path().join("assets")).unwrap();
    std::fs::write(
        temp.path().join("settings/project/tags.acaciadata"),
        "type = \"TagSettings\"\ntags = [\"Enemy\", \"Enemy.Boss\", \"Quest.Target\"]\n",
    )
    .unwrap();
    std::fs::write(
        temp.path()
            .join("settings/project/render_layers.acaciadata"),
        "layer_names = \"Default,UI\"\n",
    )
    .unwrap();
    std::fs::write(
        temp.path().join("settings/project/collision.acaciadata"),
        "layer_names = \"Default,Enemy\"\n[presets.Enemy]\nmembership = 2\nmask = 1\n",
    )
    .unwrap();
    let mut state = EditorState::default();
    state.set_project("Test", temp.path().to_string_lossy().to_string(), "ready");
    state.set_settings_categories(vec![
        crate::settings_fields::SettingsCategory::new("tags", "Tags", TagSettings::schema()),
        crate::settings_fields::SettingsCategory::new(
            "collision",
            "Collision",
            CollisionSettings::schema(),
        ),
    ]);
    let mut manifest = acacia_api_manifest::DescriptorManifest::new();
    let mut tags = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("acacia.core.Tags").unwrap(),
        "Tags",
        "Tags",
        ComponentCategory::Core,
        ComponentClassification::authoring(),
        ComponentDimension::Any
    );
    tags.fields.push(acacia_api_desc::field_descriptor!(
        "names",
        "Tags",
        FieldType::Array {
            element: Box::new(FieldType::String)
        }
    ));
    manifest.components.push(tags);
    let mut collider = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("acacia.physics2d.ColliderProps2D").unwrap(),
        "ColliderProps2D",
        "Collider",
        ComponentCategory::Physics,
        ComponentClassification::authoring(),
        ComponentDimension::Any
    );
    let fields = ["membership", "mask"].map(|name| {
        let mut field = acacia_api_desc::field_descriptor!(name, name, FieldType::U32);
        field
            .attributes
            .push(acacia_api_desc::FieldAttribute::marker("PhysicsLayers"));
        field
    });
    collider.fields.push(acacia_api_desc::field_descriptor!(
        "filter",
        "Filter",
        FieldType::Table {
            fields: fields.into()
        }
    ));
    manifest.components.push(collider);
    state.set_component_manifest(manifest);
    let mut node = Node::new("node", "Enemy");
    node.components = toml::from_str("[Tags]\nnames = [\"Enemy.Boss\"]\n[ColliderProps2D.filter]\nmembership = 1\nmask = 4294967295\n").unwrap();
    state.set_nodes(vec![node]);
    state.select_node("node");
    (temp, state)
}

#[test]
fn tags_offer_registered_names_and_reject_unknown_and_duplicate_entries() {
    let (_temp, mut state) = state();
    let row = state
        .component_inspector_fields(&state.nodes[0])
        .into_iter()
        .find(|row| row.field_key == "names[0]")
        .unwrap();
    assert_eq!(row.editor_kind, "enum");
    assert!(row.enum_variants.contains(&"Quest".to_string()));
    assert!(state
        .set_node_component_field("node", "Tags", "names[0]", "Unknown")
        .is_err());
    state
        .mutate_node_component_array(
            "node",
            "Tags",
            "names",
            crate::state::field_path::ComponentArrayOp::Insert,
        )
        .unwrap();
    assert!(state
        .set_node_component_field("node", "Tags", "names[1]", "Enemy.Boss")
        .is_err());
    state
        .set_node_component_field("node", "Tags", "names[1]", "Quest.Target")
        .unwrap();
    assert_eq!(
        state.nodes[0].components["Tags"]["names"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    state.undo();
    assert_ne!(
        state.nodes[0].components["Tags"]["names"][1].as_str(),
        Some("Quest.Target")
    );
}

#[test]
fn preset_copies_filter_and_physics_names_are_independent_of_render_names() {
    let (temp, mut state) = state();
    let row = state
        .component_inspector_fields(&state.nodes[0])
        .into_iter()
        .find(|row| row.field_key == "filter.mask")
        .unwrap();
    assert_eq!(row.editor_kind, "flags");
    assert_eq!(row.enum_variants[1], "Enemy");
    state
        .set_node_component_field("node", "ColliderProps2D", "__collision_preset", "Enemy")
        .unwrap();
    assert_eq!(
        state.nodes[0].components["ColliderProps2D"]["filter"]["membership"].as_integer(),
        Some(2)
    );
    crate::project::set_project_setting_journaled(&mut state, "collision/presets[0].mask", "4")
        .unwrap();
    assert_eq!(
        state.nodes[0].components["ColliderProps2D"]["filter"]["mask"].as_integer(),
        Some(1)
    );
    state
        .set_node_component_field("node", "ColliderProps2D", "filter.mask", "2147483648")
        .unwrap();
    assert_eq!(
        state.nodes[0].components["ColliderProps2D"]["filter"]["mask"].as_integer(),
        Some(2147483648)
    );
    assert!(state
        .set_node_component_field("node", "ColliderProps2D", "filter.mask", "-1")
        .is_err());
    assert!(temp
        .path()
        .join("settings/project/collision.acaciadata")
        .exists());
}

#[test]
fn rename_updates_disk_open_world_and_cached_instance_overrides_with_undo() {
    let (temp, mut state) = state();
    let path = temp.path().join("assets/enemy.acacia");
    let source = "[node.components.Tags]\nnames = [\"Enemy.Boss\"]\n";
    std::fs::write(&path, source).unwrap();
    state.nodes[0].overrides =
        Some(toml::from_str("schema = 1\n[components.Tags]\nnames = [\"Enemy.Boss\"]\n").unwrap());
    let mut cached: acacia_node::NodeFile = toml::from_str("[node_file]\nformat_version = 1\nid = \"00000000-0000-0000-0000-000000000001\"\nname = \"Enemy\"\n[[node]]\nid = \"00000000-0000-0000-0000-000000000002\"\nname = \"Enemy\"\ndimension = \"general\"\n[node.components.Tags]\nnames = [\"Enemy.Boss\"]\n").unwrap();
    rewrite_source(&mut cached, "Enemy", "Enemy");
    state.node_asset_sources.insert("cached".into(), cached);
    let op = crate::project::set_project_setting_journaled(&mut state, "tags/tags[0]", "Opponent")
        .unwrap();
    assert!(std::fs::read_to_string(&path)
        .unwrap()
        .contains("Opponent.Boss"));
    assert_eq!(
        state.nodes[0].components["Tags"]["names"][0].as_str(),
        Some("Opponent.Boss")
    );
    assert_eq!(
        state.nodes[0].overrides.as_ref().unwrap()["components"]["Tags"]["names"][0].as_str(),
        Some("Opponent.Boss")
    );
    assert_eq!(
        state.node_asset_sources["cached"].nodes[0].components["Tags"]["names"][0].as_str(),
        Some("Opponent.Boss")
    );
    op.undo().unwrap();
    state.undo();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), source);
    assert_eq!(
        state.nodes[0].components["Tags"]["names"][0].as_str(),
        Some("Enemy.Boss")
    );
    assert_eq!(
        state.node_asset_sources["cached"].nodes[0].components["Tags"]["names"][0].as_str(),
        Some("Enemy.Boss")
    );
    op.redo().unwrap();
    state.redo();
    assert_eq!(
        state.nodes[0].components["Tags"]["names"][0].as_str(),
        Some("Opponent.Boss")
    );
    assert!(crate::project::set_project_setting_journaled(&mut state, "tags/tags[0]", "").is_err());
}

#[test]
fn instance_tags_and_filters_store_root_field_overrides_and_revert() {
    let (_temp, mut state) = state();
    let source_id = uuid::Uuid::new_v4();
    let source: acacia_node::NodeFile = toml::from_str(&format!(
        r#"
[node_file]
format_version = 1
id = "{}"
name = "Enemy"
[[node]]
id = "{source_id}"
name = "Enemy"
dimension = "general"
[node.components.Tags]
names = ["Enemy.Boss"]
[node.components.ColliderProps2D.filter]
membership = 1
mask = 4294967295
"#,
        uuid::Uuid::new_v4()
    ))
    .unwrap();
    state
        .node_asset_sources
        .insert("enemy.acacia".into(), source);
    let root_id = uuid::Uuid::new_v4().to_string();
    let mut instance = Node::new(root_id.clone(), "Enemy");
    instance.instance = Some("enemy.acacia".into());
    state.set_nodes(vec![instance]);
    state
        .set_node_component_field(&root_id, "Tags", "names[0]", "Quest.Target")
        .unwrap();
    state
        .set_node_component_field(&root_id, "ColliderProps2D", "filter.mask", "2")
        .unwrap();
    let rows = state.component_inspector_fields(&state.expanded_nodes[0]);
    assert!(
        rows.iter()
            .find(|row| row.field_key == "names[0]")
            .unwrap()
            .is_overridden
    );
    assert!(
        rows.iter()
            .find(|row| row.field_key == "filter.mask")
            .unwrap()
            .is_overridden
    );
    let overrides = state.nodes[0].overrides.as_ref().unwrap();
    assert_eq!(
        overrides["components"]["Tags"]["names"][0].as_str(),
        Some("Quest.Target")
    );
    assert_eq!(
        overrides["components"]["ColliderProps2D"]["filter"]["mask"].as_integer(),
        Some(2)
    );
    state
        .revert_instance_property(&root_id, "Tags", "names[0]")
        .unwrap();
    state
        .revert_instance_property(&root_id, "ColliderProps2D", "filter.mask")
        .unwrap();
    assert!(state.nodes[0].overrides.is_none());
}
