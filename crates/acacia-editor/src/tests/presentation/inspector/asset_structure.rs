//! The read-only rows a selected node asset's structure shows for the
//! components and scripts of its selected node.

use acacia_node::NODE_FILE_FORMAT as NODE_FORMAT;

use crate::presentation::asset_inspector::node_asset_inspector_rows;
use crate::state::AssetEntry;
use acacia_api_desc::ComponentCategory;

/// A node asset's structure shows the `Group` foldouts of its components and
/// scripts as a node's Inspector does, read-only, and folding a foldout or a
/// section hides the rows under it.
#[test]
fn asset_structure_rows_fold_their_groups_and_sections() {
    const NODE: &str = "22222222-2222-4222-8222-222222222222";
    let temp = tempfile::tempdir().unwrap();
    let asset_path = temp.path().join("assets/node-assets/card.acacia");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(
        &asset_path,
        format!(
            r#"[node_file]
id = "11111111-1111-4111-8111-111111111111"
name = "Card"
format_version = {NODE_FORMAT}

[[node]]
id = "{NODE}"
name = "Card"
order = 0
dimension = "general"

[node.components.Health]
hp = 1
speed = 2.0
drag = 3.0
armor = 4.0

[node.scripts."Game.Mover"]
hp = 1
speed = 2.0
drag = 3.0
armor = 4.0
"#
        ),
    )
    .unwrap();
    let field = |name: &str, ty, attribute: Option<(&str, serde_json::Value)>| {
        let mut field = acacia_api_desc::field_descriptor!(name, name, ty);
        field.attributes = attribute
            .into_iter()
            .map(|(name, arguments)| acacia_api_desc::FieldAttribute {
                name: name.to_string(),
                arguments,
            })
            .collect();
        field
    };
    let fields = vec![
        field("hp", acacia_api_desc::FieldType::I64, None),
        field(
            "speed",
            acacia_api_desc::FieldType::F32,
            Some(("Group", serde_json::json!({ "label": "Motion" }))),
        ),
        field(
            "drag",
            acacia_api_desc::FieldType::F32,
            Some(("EndGroup", serde_json::Value::Null)),
        ),
        field("armor", acacia_api_desc::FieldType::F32, None),
    ];
    let mut state = crate::state::EditorState::default();
    let mut descriptor = acacia_api_desc::component_descriptor!(
        acacia_api_desc::DescriptorKey::new("game.Health").unwrap(),
        "Health",
        "Health",
        ComponentCategory::Core,
        acacia_api_desc::ComponentClassification::authoring(),
        acacia_api_desc::ComponentDimension::Any,
    );
    descriptor.fields.clone_from(&fields);
    let mut manifest = acacia_api_manifest::DescriptorManifest::new();
    manifest.components.push(descriptor);
    state.set_component_manifest(manifest);
    let mut mover =
        crate::state::ScriptBehaviorEntry::managed("Game.Mover", "Mover", 1, 0, crate::state::NodeDimension::General)
            .unwrap();
    mover.descriptor.fields = fields;
    state.set_project("Test", temp.path().display().to_string(), "Project loaded.");
    state.set_script_behavior_manifest(vec![mover], None);
    state.set_assets(vec![AssetEntry::new(
        "node-asset",
        "card.acacia",
        "acacia.node.nodeasset",
        "assets/node-assets/card.acacia",
    )]);
    state.select_asset("node-asset");

    let rows = |state: &crate::state::EditorState, owner: &str| {
        node_asset_inspector_rows(&state.snapshot(), NODE)
            .unwrap()
            .into_iter()
            .filter(|row| row.component == owner)
            .collect::<Vec<_>>()
    };
    let shown = |state: &crate::state::EditorState, owner: &str| {
        rows(state, owner)
            .into_iter()
            .filter(|row| row.editor_kind != "section-header")
            .map(|row| match row.editor_kind.as_str() {
                "group-header" => format!("[{}]", row.group),
                _ => row.name,
            })
            .collect::<Vec<_>>()
    };
    let header = |state: &crate::state::EditorState, owner: &str, kind: &str| {
        rows(state, owner)
            .into_iter()
            .find(|row| row.editor_kind == kind)
            .unwrap()
    };
    let open = ["hp", "[Motion]", "speed", "drag", "armor"];
    for owner in ["Health", "Game.Mover"] {
        assert_eq!(shown(&state, owner), open, "{owner}");
        assert!(
            rows(&state, owner)
                .iter()
                .filter(|row| !row.field_key.is_empty() && row.editor_kind != "group-header")
                .all(|row| !row.editable)
        );
    }
    let motion = header(&state, "Health", "group-header");
    assert!(!motion.collapsed);
    state.toggle_section_fold(&motion.field_key);
    assert!(header(&state, "Health", "group-header").collapsed);
    assert_eq!(shown(&state, "Health"), ["hp", "[Motion]", "armor"]);
    assert_eq!(shown(&state, "Game.Mover"), open);
    let section = header(&state, "Health", "section-header");
    state.toggle_section_fold(&section.field_key);
    assert!(header(&state, "Health", "section-header").collapsed);
    assert!(shown(&state, "Health").is_empty());
    state.toggle_section_fold(&section.field_key);
    state.toggle_section_fold(&motion.field_key);
    assert_eq!(shown(&state, "Health"), open);
}
