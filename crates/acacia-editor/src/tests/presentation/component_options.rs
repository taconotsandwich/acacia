use super::*;

#[test]
fn component_picker_keeps_all_attachable_components_in_a_category() {
    let mut state = crate::state::EditorState::default();
    state.set_nodes(vec![node("node-1", "Player", None, 0)]);
    state.select_node("node-1");
    let mut manifest = acacia_api_manifest::DescriptorManifest::new();
    for name in ["Health", "Inventory", "Movement"] {
        manifest
            .components
            .push(acacia_api_desc::component_descriptor!(
                acacia_api_desc::DescriptorKey::new(format!("game.{name}")).unwrap(),
                name,
                name,
                ComponentCategory::Core,
                acacia_api_desc::ComponentClassification::authoring(),
                acacia_api_desc::ComponentDimension::Any,
            ));
    }
    state.set_component_manifest(manifest);
    let snapshot = state.snapshot();
    let rows = component_options(&snapshot, "core");
    assert_eq!(
        rows.iter()
            .map(|row| row.value.as_str())
            .collect::<Vec<_>>(),
        ["Health", "Inventory", "Movement"]
    );
}

#[test]
fn component_options_use_native_components_and_compiled_scripts_not_script_assets() {
    let mut state = crate::state::EditorState::default();
    state.set_nodes(vec![node("node-1", "Player", None, 0)]);
    state.select_node("node-1");
    state.set_assets(vec![AssetEntry::new(
        "script-asset",
        "Fake.cs",
        "Script",
        "assets/scripts/csharp/Fake.cs",
    )]);
    state.set_script_behavior_manifest(
        vec![
            ScriptBehaviorEntry::managed(
                "Game.RealBehavior".to_string(),
                "RealBehavior".to_string(),
                1,
                0,
                crate::state::ScriptDimension::General,
            )
            .unwrap(),
        ],
        None,
    );
    let mut descriptor = acacia_api_desc::component_descriptor!(
        acacia_api_desc::DescriptorKey::new("game.Health").unwrap(),
        "Health",
        "Health",
        ComponentCategory::Core,
        acacia_api_desc::ComponentClassification::authoring(),
        acacia_api_desc::ComponentDimension::Any,
    );
    descriptor.fields.push(acacia_api_desc::field_descriptor!(
        "value",
        "Value",
        acacia_api_desc::FieldType::F32,
    ));
    let mut manifest = acacia_api_manifest::DescriptorManifest::new();
    manifest.components.push(descriptor);
    state.set_component_manifest(manifest);
    let snapshot = state.snapshot();

    let rows = component_options(&snapshot, "e");

    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].kind.as_str(), "Component");
    assert_eq!(rows[0].name.as_str(), "Health");
    assert_eq!(rows[0].value.as_str(), "Health");
    // Category alone, no redundant "Health (game.Health)" DescriptorKey
    // parenthetical (dogfood finding E13).
    assert_eq!(rows[0].path.as_str(), "Core");
    assert_eq!(rows[1].kind.as_str(), "Script");
    assert_eq!(rows[1].name.as_str(), "RealBehavior");
    // One branch serves both kinds now, so a script's caption is its
    // descriptor category, as a native component's is.
    assert_eq!(rows[1].path.as_str(), "Script");
    assert_eq!(rows[1].value.as_str(), "Game.RealBehavior");
    assert_eq!(
        component_picker_message(&snapshot),
        "No attachable components"
    );
}

#[test]
fn component_options_use_locked_inspector_target_not_active_selection() {
    let mut active = node("active", "Active", None, 1);
    active.components.insert(
        "Health".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::new()),
    );
    let mut state = crate::state::EditorState::default();
    state.set_nodes(vec![node("locked", "Locked", None, 0), active]);
    state.select_node("locked");
    state.set_inspector_locked(true);
    state.select_node("active");

    let mut descriptor = acacia_api_desc::component_descriptor!(
        acacia_api_desc::DescriptorKey::new("game.Health").unwrap(),
        "Health",
        "Health",
        ComponentCategory::Core,
        acacia_api_desc::ComponentClassification::authoring(),
        acacia_api_desc::ComponentDimension::Any,
    );
    descriptor.fields.push(acacia_api_desc::field_descriptor!(
        "value",
        "Value",
        acacia_api_desc::FieldType::F32,
    ));
    let mut manifest = acacia_api_manifest::DescriptorManifest::new();
    manifest.components.push(descriptor);
    state.set_component_manifest(manifest);

    let snapshot = state.snapshot();
    let rows = component_options(&snapshot, "");

    assert_eq!(snapshot.selected_node_id, "active");
    assert_eq!(snapshot.inspector_target_id, "locked");
    assert_eq!(
        rows.iter()
            .map(|row| (row.kind.as_str(), row.name.as_str()))
            .collect::<Vec<_>>(),
        [(COMPONENT_GROUP_KIND, "Core"), ("Component", "Health")]
    );
}

#[test]
fn component_picker_message_surfaces_manifest_errors_when_no_components_exist() {
    let mut state = crate::state::EditorState::default();
    state.set_nodes(vec![node("node-1", "Player", None, 0)]);
    state.select_node("node-1");
    state.set_script_behavior_manifest(
        Vec::new(),
        Some("compiled script manifest was not found".to_string()),
    );
    let snapshot = state.snapshot();

    assert!(component_options(&snapshot, "").is_empty());
    assert_eq!(
        component_picker_message(&snapshot),
        "compiled script manifest was not found"
    );
    assert!(component_picker_needs_build(&snapshot));
}

/// Regression for dogfood finding E21: native component descriptors
/// (Transform, Camera3D, ...) load unconditionally at project open and are
/// never empty, so a fresh/never-built project still has `component_options`
/// entries from those descriptors. The real script-discovery error must still
/// surface (and drive the Add Component popup's Build Scripts CTA) even
/// though `component_descriptors` is non-empty -- gating on it (the old bug)
/// would hide the error behind the generic "No attachable components"
/// fallback forever.
#[test]
fn component_picker_message_surfaces_manifest_error_even_with_native_components() {
    let mut state = crate::state::EditorState::default();
    state.set_nodes(vec![node("node-1", "Player", None, 0)]);
    state.select_node("node-1");
    state.set_script_behavior_manifest(
        Vec::new(),
        Some(
            "compiled script manifest was not found; run Build Scripts to generate compiled \
             script discovery"
                .to_string(),
        ),
    );
    let mut descriptor = acacia_api_desc::component_descriptor!(
        acacia_api_desc::DescriptorKey::new("game.Health").unwrap(),
        "Health",
        "Health",
        ComponentCategory::Core,
        acacia_api_desc::ComponentClassification::authoring(),
        acacia_api_desc::ComponentDimension::Any,
    );
    descriptor.fields.push(acacia_api_desc::field_descriptor!(
        "value",
        "Value",
        acacia_api_desc::FieldType::F32,
    ));
    let mut manifest = acacia_api_manifest::DescriptorManifest::new();
    manifest.components.push(descriptor);
    state.set_component_manifest(manifest);
    let snapshot = state.snapshot();

    assert!(!snapshot.component_descriptors.is_empty());
    assert_eq!(
        component_picker_message(&snapshot),
        "compiled script manifest was not found; run Build Scripts to generate compiled script \
         discovery"
    );
    assert!(component_picker_needs_build(&snapshot));
}

#[test]
fn component_picker_needs_build_is_false_once_scripts_are_compiled() {
    let mut state = crate::state::EditorState::default();
    state.set_nodes(vec![node("node-1", "Player", None, 0)]);
    state.select_node("node-1");
    state.set_script_behavior_manifest(
        vec![
            ScriptBehaviorEntry::managed(
                "Game.RealBehavior".to_string(),
                "RealBehavior".to_string(),
                1,
                0,
                crate::state::ScriptDimension::General,
            )
            .unwrap(),
        ],
        None,
    );
    let snapshot = state.snapshot();

    assert!(!component_picker_needs_build(&snapshot));
    assert_eq!(
        component_picker_message(&snapshot),
        "No attachable components"
    );
}

/// The Add Component picker for a general node offers only `Any` components
/// and only `general`-dimension scripts — never a `Requires3D` component or an
/// `AcaciaScript3D`, which have no transform to bind on a general node.
#[test]
fn component_options_for_general_node_offer_only_any_and_general() {
    use crate::state::{NodeDimension, ScriptDimension};
    use acacia_api_desc::{
        ComponentCategory, ComponentClassification, ComponentDimension, DescriptorKey,
    };
    use acacia_api_manifest::DescriptorManifest;

    let mut state = crate::state::EditorState::default();
    state.set_nodes(vec![Node::new_with_dimension(
        "logic",
        "Logic",
        NodeDimension::General,
    )]);
    state.select_node("logic");

    let mk = |key: &str, name: &str, dim: ComponentDimension| {
        acacia_api_desc::component_descriptor!(
            DescriptorKey::new(key).unwrap(),
            name,
            name,
            ComponentCategory::Core,
            ComponentClassification::authoring(),
            dim,
        )
    };
    let mut manifest = DescriptorManifest::new();
    manifest
        .components
        .push(mk("game.AnyThing", "AnyThing", ComponentDimension::Any));
    manifest.components.push(mk(
        "game.ThreeDThing",
        "ThreeDThing",
        ComponentDimension::Requires3D,
    ));
    state.set_component_manifest(manifest);

    let general_script = ScriptBehaviorEntry::managed(
        "Game.Manager".to_string(),
        "Manager".to_string(),
        1,
        0,
        ScriptDimension::General,
    )
    .unwrap();
    let script_3d = ScriptBehaviorEntry::managed(
        "Game.Mover3D".to_string(),
        "Mover3D".to_string(),
        2,
        0,
        ScriptDimension::D3,
    )
    .unwrap();
    state.set_script_behavior_manifest(vec![general_script, script_3d], None);

    let snapshot = state.snapshot();
    let rows = component_options(&snapshot, "");
    let names: Vec<&str> = rows.iter().map(|row| row.name.as_str()).collect();

    assert!(
        names.contains(&"AnyThing"),
        "Any component is offered: {names:?}"
    );
    assert!(
        names.contains(&"Manager"),
        "general script is offered: {names:?}"
    );
    assert!(
        !names.contains(&"ThreeDThing"),
        "a Requires3D component must not be offered on a general node: {names:?}"
    );
    assert!(
        !names.contains(&"Mover3D"),
        "an AcaciaScript3D must not be offered on a general node: {names:?}"
    );
}

/// The transforms are a node's dimension and `Disabled` is its active flag:
/// the engine owns them, so the picker never offers them on any node kind,
/// while a dimensional node still shows its Transform section.
#[test]
fn component_options_never_offer_transforms_or_disabled() {
    use crate::state::{NodeDimension, SectionKind};

    let internal = [
        "Disabled",
        "LocalTransform2D",
        "GlobalTransform2D",
        "LocalTransform3D",
        "GlobalTransform3D",
    ];
    for dimension in [NodeDimension::General, NodeDimension::D2, NodeDimension::D3] {
        let mut node = Node::new_with_dimension("node", "Node", dimension);
        if dimension == NodeDimension::D2 {
            node = node.with_transform_2d(Default::default());
        }
        let mut state = crate::state::EditorState::default();
        state.set_nodes(vec![node]);
        state.select_node("node");
        state.set_component_manifest(acacia_editor_manifest::build_builtin_manifest().unwrap());
        let snapshot = state.snapshot();

        let offered: Vec<String> = component_options(&snapshot, "")
            .into_iter()
            .map(|row| row.value)
            .collect();
        assert!(
            !offered.is_empty(),
            "{dimension:?} node is offered some component"
        );
        for name in internal {
            assert!(
                !offered.iter().any(|value| value == name),
                "{dimension:?} node is offered `{name}`: {offered:?}"
            );
        }
        let has_transform = snapshot
            .inspector_sections
            .iter()
            .any(|section| section.kind == SectionKind::Transform);
        assert_eq!(has_transform, dimension != NodeDimension::General);
    }
}

/// A script row is named by its descriptor's display name, the same field a
/// native component row reads, so a script's presentation reaches the picker
/// instead of being dropped with the rest of its descriptor at load.
#[test]
fn component_options_show_the_script_descriptor_display_name() {
    let descriptor = acacia_api_desc::component_descriptor!(
        acacia_api_desc::DescriptorKey::new("script://Rust/game::PlayerHealth").unwrap(),
        "PlayerHealth",
        "Player Health",
        ComponentCategory::Scripting,
        acacia_api_desc::ComponentClassification::authoring(),
        acacia_api_desc::ComponentDimension::Any,
    );
    let manifest = serde_json::json!({
        "schemaVersion": 1,
        "behaviors": [{
            "fullName": "game::PlayerHealth",
            "name": "PlayerHealth",
            "typeId": 5,
            "callbackMask": 0,
            "descriptor": descriptor,
        }],
    });
    let temp = tempfile::tempdir().unwrap();
    let scripts = temp.path().join("builds/editor/debug/scripts-native");
    std::fs::create_dir_all(&scripts).unwrap();
    std::fs::write(
        scripts.join("native_behavior_manifest.json"),
        manifest.to_string(),
    )
    .unwrap();
    let behaviors = crate::project::load_native_script_behaviors(temp.path()).unwrap();

    let mut state = crate::state::EditorState::default();
    state.set_nodes(vec![node("node-1", "Player", None, 0)]);
    state.select_node("node-1");
    state.set_native_script_behaviors(behaviors);
    let rows = component_options(&state.snapshot(), "");

    assert_eq!(
        rows.iter()
            .map(|row| (row.kind.as_str(), row.name.as_str(), row.value.as_str()))
            .collect::<Vec<_>>(),
        [
            (COMPONENT_GROUP_KIND, "Script", "Script"),
            ("Script", "Player Health", "game::PlayerHealth")
        ]
    );
}

/// A descriptor for the picker tests: `name` in `category` at `order`.
fn placed(
    key: &str,
    name: &str,
    display: &str,
    category: ComponentCategory,
    order: i32,
) -> acacia_api_desc::ComponentDescriptor {
    let mut descriptor = acacia_api_desc::component_descriptor!(
        acacia_api_desc::DescriptorKey::new(key).unwrap(),
        name,
        display,
        category,
        acacia_api_desc::ComponentClassification::authoring(),
        acacia_api_desc::ComponentDimension::Any,
    );
    descriptor.menu_order = order;
    descriptor
}

/// A managed script whose descriptor sits at `display` in `category`.
fn placed_script(
    full_name: &str,
    display: &str,
    category: ComponentCategory,
    order: i32,
) -> ScriptBehaviorEntry {
    let simple = full_name.rsplit('.').next().unwrap();
    let mut entry = ScriptBehaviorEntry::managed(
        full_name.to_string(),
        simple.to_string(),
        acacia_scripting_core::ScriptTypeId::from_name(full_name).0,
        0,
        crate::state::ScriptDimension::General,
    )
    .unwrap();
    entry.descriptor.display_name = display.to_string();
    entry.descriptor.category = category;
    entry.descriptor.menu_order = order;
    entry
}

/// The Add Component state the picker grouping tests share: two native
/// components in Core, one in a custom group, and scripts placed by
/// `AddComponentMenu` into that group and into a group of their own.
fn grouped_picker_state() -> crate::state::EditorState {
    let mut state = crate::state::EditorState::default();
    state.set_nodes(vec![node("node-1", "Player", None, 0)]);
    state.select_node("node-1");
    let mut manifest = acacia_api_manifest::DescriptorManifest::new();
    manifest.components.extend([
        placed("game.Tag", "Tag", "Tag", ComponentCategory::Core, 0),
        placed("game.Name", "Name", "Name", ComponentCategory::Core, 0),
        placed(
            "game.Spawner",
            "Spawner",
            "Spawner",
            ComponentCategory::Custom("Gameplay".into()),
            5,
        ),
    ]);
    state.set_component_manifest(manifest);
    state.set_script_behavior_manifest(
        vec![
            placed_script(
                "Game.Health",
                "Health",
                ComponentCategory::Custom("Gameplay".into()),
                10,
            ),
            placed_script(
                "Game.Armor",
                "Armor",
                ComponentCategory::Custom("Gameplay".into()),
                10,
            ),
            placed_script(
                "Game.Respawn",
                "Respawn",
                ComponentCategory::Custom("Gameplay".into()),
                -1,
            ),
            placed_script(
                "Game.Patrol",
                "Patrol",
                ComponentCategory::Custom("AI/Movement".into()),
                0,
            ),
        ],
        None,
    );
    state
}

/// Without a filter the picker groups by category, a script's
/// `AddComponentMenu` path naming its group, and orders each group by menu
/// order and then by name, native components and scripts alike.
#[test]
fn component_options_group_by_menu_path_and_order() {
    let rows = component_options(&grouped_picker_state().snapshot(), "");

    assert_eq!(
        rows.iter()
            .map(|row| (row.kind.as_str(), row.name.as_str(), row.path.as_str()))
            .collect::<Vec<_>>(),
        [
            (COMPONENT_GROUP_KIND, "AI/Movement", ""),
            ("Script", "Patrol", ""),
            (COMPONENT_GROUP_KIND, "Core", ""),
            ("Component", "Name", ""),
            ("Component", "Tag", ""),
            (COMPONENT_GROUP_KIND, "Gameplay", ""),
            ("Script", "Respawn", ""),
            ("Component", "Spawner", ""),
            ("Script", "Armor", ""),
            ("Script", "Health", ""),
        ]
    );
    assert_eq!(rows[1].value, "Game.Patrol");
    assert_eq!(rows[0].value, "AI/Movement");
}

/// A filter flattens the picker to the matches, sorted by name and each
/// captioned with the group it sits in, with no group rows.
#[test]
fn component_options_flatten_with_path_caption_while_filtering() {
    let state = grouped_picker_state();

    let rows = component_options(&state.snapshot(), "a");
    assert_eq!(
        rows.iter()
            .map(|row| (row.kind.as_str(), row.name.as_str(), row.path.as_str()))
            .collect::<Vec<_>>(),
        [
            ("Script", "Armor", "Gameplay"),
            ("Script", "Health", "Gameplay"),
            ("Component", "Name", "Core"),
            ("Script", "Patrol", "AI/Movement"),
            ("Script", "Respawn", "Gameplay"),
            ("Component", "Spawner", "Gameplay"),
            ("Component", "Tag", "Core"),
        ]
    );

    let rows = component_options(&state.snapshot(), "movement");
    assert_eq!(
        rows.iter()
            .map(|row| (row.name.as_str(), row.path.as_str()))
            .collect::<Vec<_>>(),
        [("Patrol", "AI/Movement")]
    );
}

/// `HideInAddComponentMenu` keeps a script out of the picker only: it still
/// attaches by name and shows its section in the inspector.
#[test]
fn hidden_script_is_absent_from_picker_but_inspectable() {
    let mut state = grouped_picker_state();
    let mut hidden = placed_script("Game.Internal", "Internal", ComponentCategory::Scripting, 0);
    hidden.descriptor.classification.authoring = false;
    hidden.descriptor.classification.hidden = true;
    let mut behaviors = state.snapshot().script_behaviors;
    behaviors.push(hidden);
    state.set_script_behavior_manifest(behaviors, None);

    for filter in ["", "internal"] {
        assert!(
            !component_options(&state.snapshot(), filter)
                .iter()
                .any(|row| row.value == "Game.Internal"),
            "a hidden script is offered for {filter:?}"
        );
    }

    state
        .attach_script_to_node("node-1", "Game.Internal")
        .unwrap();
    let snapshot = state.snapshot();
    let section = snapshot
        .inspector_sections
        .iter()
        .find(|section| section.kind == crate::state::SectionKind::Script)
        .expect("the hidden script has an inspector section");
    assert_eq!(section.component, "Game.Internal");
    assert!(section.is_removable);
}
