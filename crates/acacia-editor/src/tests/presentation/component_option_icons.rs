use crate::presentation::options::{COMPONENT_GROUP_KIND, component_options};
use crate::state::{EditorState, Node, ScriptBehaviorEntry, ScriptDimension};
use acacia_api_desc::{
    ComponentCategory, ComponentClassification, ComponentDescriptor, ComponentDimension,
    DescriptorKey, EditorIcons,
};

fn state() -> EditorState {
    let mut state = EditorState::default();
    state.set_nodes(vec![Node::new("node", "Node")]);
    state.select_node("node");
    state
}

fn component(name: &str, display: &str) -> ComponentDescriptor {
    ComponentDescriptor::new(
        DescriptorKey::new(format!("game.{name}")).unwrap(),
        name,
        ComponentDimension::Any,
    )
    .with_authoring(
        display,
        ComponentCategory::Core,
        ComponentClassification::authoring(),
    )
}

fn script(name: &str, icon: Option<&str>) -> ScriptBehaviorEntry {
    let mut entry = ScriptBehaviorEntry::managed(
        format!("Game.{name}"),
        name,
        acacia_scripting_core::ScriptTypeId::from_name(name).0,
        0,
        ScriptDimension::General,
    )
    .unwrap();
    entry.descriptor.icon = icon.map(str::to_owned);
    entry
}

#[test]
fn component_options_preserve_descriptor_icons_when_display_labels_collide_or_change() {
    let mut state = state();
    let mut manifest = acacia_api_manifest::DescriptorManifest::new();
    manifest.components.extend([
        component("First", "Shared title").with_icon(EditorIcons::CAMERA),
        component("Second", "Shared title").with_icon(EditorIcons::MOON),
        component("Third", "Shared title"),
    ]);
    state.set_component_manifest(manifest);
    let mut snapshot = state.snapshot();

    for filter in ["", "shared"] {
        let rows = component_options(&snapshot, filter);
        for (value, icon) in [
            ("First", EditorIcons::CAMERA),
            ("Second", EditorIcons::MOON),
            ("Third", EditorIcons::DOCUMENT),
        ] {
            let row = rows.iter().find(|row| row.value == value).unwrap();
            assert_eq!(row.name, "Shared title");
            assert_eq!(row.icon, icon);
        }
    }

    snapshot
        .component_descriptors
        .iter_mut()
        .find(|descriptor| descriptor.name == "First")
        .unwrap()
        .display_name = "An unrelated title".into();
    let rows = component_options(&snapshot, "unrelated");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].value, "First");
    assert_eq!(rows[0].icon, EditorIcons::CAMERA);
}

#[test]
fn script_options_preserve_editor_names_and_project_paths_and_supply_the_default() {
    let state = state();
    let project_icon = "assets/icons/custom-script.png";
    let mut snapshot = state.snapshot();
    snapshot.script_behaviors = vec![
        script("NamedScript", Some(EditorIcons::SPARKLES)),
        script("ProjectScript", Some(project_icon)),
        script("DefaultScript", None),
    ];

    for filter in ["", "script"] {
        let rows = component_options(&snapshot, filter);
        for (value, icon) in [
            ("Game.NamedScript", EditorIcons::SPARKLES),
            ("Game.ProjectScript", project_icon),
            ("Game.DefaultScript", EditorIcons::SCRIPT),
        ] {
            let row = rows.iter().find(|row| row.value == value).unwrap();
            assert_eq!(row.kind, "Script");
            assert_eq!(row.icon, icon);
        }
    }
}

#[test]
fn component_category_headers_have_no_icon() {
    let mut state = state();
    let mut manifest = acacia_api_manifest::DescriptorManifest::new();
    manifest
        .components
        .push(component("Camera", "Camera").with_icon(EditorIcons::CAMERA));
    state.set_component_manifest(manifest);
    state.set_script_behavior_manifest(vec![script("CustomScript", None)], None);

    let rows = component_options(&state.snapshot(), "");
    let groups = rows
        .iter()
        .filter(|row| row.kind == COMPONENT_GROUP_KIND)
        .collect::<Vec<_>>();
    assert_eq!(groups.len(), 2);
    assert!(groups.iter().all(|row| row.icon.is_empty()));
    assert!(
        rows.iter()
            .filter(|row| row.kind != COMPONENT_GROUP_KIND)
            .all(|row| !row.icon.is_empty())
    );
}
