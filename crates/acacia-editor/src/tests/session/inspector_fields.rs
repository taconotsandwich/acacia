use super::*;
use crate::state::{EditorState, Node};

fn session(project: &str) -> EditorSession {
    let mut state = EditorState::default();
    state.set_project("Inspector", project, "Loaded");
    state.set_nodes(vec![Node::new("a", "A"), Node::new("b", "B")]);
    state.select_node("a");
    EditorSession::from_state(state)
}

fn position_stamp(session: &EditorSession) -> String {
    let snapshot = session.snapshot();
    InspectorPanel::from_snapshot(&snapshot, &AssetStructurePanel::from_snapshot(&snapshot))
        .rows
        .into_iter()
        .find(|row| row.field_key == "position")
        .unwrap()
        .stamp
}

#[test]
fn stale_selection_or_document_cannot_redirect_a_field_commit() {
    let mut first = session("/tmp/inspector-a");
    let stamp = position_stamp(&first);
    first.select_node("b");
    let before = first.snapshot().nodes;
    let result = first.edit_inspector_field(&stamp, InspectorFieldEdit::Value("9, 8, 7"));
    assert!(!result.is_success());
    assert_eq!(first.snapshot().nodes, before);
    let mut second = session("/tmp/inspector-b");
    let before = second.snapshot().nodes;
    assert!(
        !second
            .edit_inspector_field(&stamp, InspectorFieldEdit::Value("9, 8, 7"))
            .is_success()
    );
    assert_eq!(second.snapshot().nodes, before);
}

#[test]
fn channels_use_current_values_and_stale_edits_cannot_overwrite_a_new_value() {
    let mut session = session("/tmp/inspector-channels");
    let stale = position_stamp(&session);
    assert!(
        session
            .set_node_transform_field("a", "position", "4, 5, 6")
            .is_success()
    );
    assert!(
        !session
            .edit_inspector_field(
                &stale,
                InspectorFieldEdit::Channel {
                    index: 0,
                    value: "9"
                }
            )
            .is_success()
    );
    let stamp = position_stamp(&session);
    assert!(
        session
            .edit_inspector_field(
                &stamp,
                InspectorFieldEdit::Channel {
                    index: 2,
                    value: "10"
                }
            )
            .is_success()
    );
    let position = |session: &EditorSession| {
        session
            .snapshot()
            .nodes
            .into_iter()
            .find(|node| node.id == "a")
            .unwrap()
            .transform_3d_shape()
            .unwrap()
            .0
    };
    assert_eq!(position(&session), [4.0, 5.0, 10.0]);
    session.undo();
    assert_eq!(position(&session), [4.0, 5.0, 6.0]);
}

#[test]
fn locked_inspector_commits_to_its_displayed_target() {
    let mut session = session("/tmp/inspector-locked");
    session.set_inspector_locked(true);
    let stamp = position_stamp(&session);
    session.select_node("b");
    assert!(
        session
            .edit_inspector_field(&stamp, InspectorFieldEdit::Value("3, 2, 1"))
            .is_success()
    );
    let snapshot = session.snapshot();
    assert_eq!(snapshot.selected_node_id, "b");
    assert_eq!(
        snapshot
            .nodes
            .iter()
            .find(|node| node.id == "a")
            .unwrap()
            .transform_3d_shape()
            .unwrap()
            .0,
        [3.0, 2.0, 1.0]
    );
    assert_eq!(
        snapshot
            .nodes
            .iter()
            .find(|node| node.id == "b")
            .unwrap()
            .transform_3d_shape()
            .unwrap()
            .0,
        [0.0; 3]
    );
}

fn panel(session: &EditorSession) -> InspectorPanel {
    let snapshot = session.snapshot();
    InspectorPanel::from_snapshot(&snapshot, &AssetStructurePanel::from_snapshot(&snapshot))
}

#[test]
fn header_rename_rejects_stale_names_and_keeps_locked_node_identity() {
    let mut session = session("/tmp/inspector-header");
    let original = panel(&session).target.stamp;
    session.set_inspector_locked(true);
    session.select_node("b");
    assert!(
        session
            .rename_inspector_target(&original, "Renamed")
            .is_success()
    );
    assert!(
        !session
            .rename_inspector_target(&original, "Stale")
            .is_success()
    );
    let snapshot = session.snapshot();
    assert_eq!(
        snapshot
            .nodes
            .iter()
            .find(|node| node.id == "a")
            .unwrap()
            .name,
        "Renamed"
    );
    assert_eq!(
        snapshot
            .nodes
            .iter()
            .find(|node| node.id == "b")
            .unwrap()
            .name,
        "B"
    );
    session.undo();
    assert_eq!(panel(&session).target.name, "A");
}

#[test]
fn locked_asset_metadata_and_commits_follow_the_inspector() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("inspector-assets");
    let (mut session, _) = EditorSession::create_project(&root, None).unwrap();
    for name in ["first.txt", "second.txt"] {
        let relative = format!("assets/{name}");
        std::fs::write(root.join(&relative), name).unwrap();
        assert!(session.register_asset(&relative).is_success());
    }
    let snapshot = session.snapshot();
    let first = snapshot
        .assets
        .iter()
        .find(|asset| asset.path == "assets/first.txt")
        .unwrap()
        .id
        .clone();
    let second = snapshot
        .assets
        .iter()
        .find(|asset| asset.path == "assets/second.txt")
        .unwrap()
        .id
        .clone();
    session.select_asset(&first);
    session.set_inspector_locked(true);
    let stamp = panel(&session).target.stamp;
    session.select_asset(&second);
    assert_eq!(panel(&session).target.asset_path, "assets/first.txt");
    assert!(
        session
            .set_inspector_asset_labels(&stamp, " locked, item, locked ")
            .is_success()
    );
    assert!(
        !session
            .set_inspector_asset_labels(&stamp, "stale")
            .is_success()
    );
    assert_eq!(panel(&session).target.asset_labels, "item, locked");
    let stamp = panel(&session).target.stamp;
    assert!(
        session
            .rename_inspector_target(&stamp, "renamed.txt")
            .is_success()
    );
    assert!(root.join("assets/renamed.txt").is_file());
    assert!(!root.join("assets/first.txt").exists());
    assert_eq!(
        std::fs::read_to_string(root.join("assets/second.txt")).unwrap(),
        "second.txt"
    );
    let snapshot = session.snapshot();
    let other = snapshot
        .assets
        .iter()
        .find(|asset| asset.id == second)
        .unwrap();
    assert_eq!(other.path, "assets/second.txt");
    assert!(other.labels.is_empty());
}

#[test]
fn node_action_uses_locked_target_and_is_undoable() {
    let mut session = session("/tmp/inspector-node-action");
    session.set_inspector_locked(true);
    let stamp = panel(&session).target.stamp;
    session.select_node("b");
    assert!(
        session
            .act_on_inspector_node(&stamp, InspectorNodeAction::SetActive(false))
            .is_success()
    );
    let snapshot = session.snapshot();
    assert_eq!(snapshot.selected_node_id, "b");
    assert!(
        !snapshot
            .nodes
            .iter()
            .find(|node| node.id == "a")
            .unwrap()
            .active
    );
    assert!(
        snapshot
            .nodes
            .iter()
            .find(|node| node.id == "b")
            .unwrap()
            .active
    );
    session.undo();
    assert!(session.snapshot().nodes.iter().all(|node| node.active));
}

#[test]
fn node_action_rejects_stale_selection_and_project_without_creating_history() {
    let mut first = session("/tmp/inspector-action-first");
    let stamp = panel(&first).target.stamp;
    first.select_node("b");
    let before = first.snapshot();
    assert!(
        !first
            .act_on_inspector_node(&stamp, InspectorNodeAction::SetActive(false))
            .is_success()
    );
    assert!(first.snapshot().nodes.iter().all(|node| node.active));
    assert_eq!(first.snapshot().undo_label, before.undo_label);
    first.undo();
    assert_eq!(first.snapshot().selected_node_id, "a");
    let mut second = session("/tmp/inspector-action-second");
    let before = second.snapshot();
    assert!(
        !second
            .act_on_inspector_node(&stamp, InspectorNodeAction::SetActive(false))
            .is_success()
    );
    assert!(second.snapshot().nodes.iter().all(|node| node.active));
    assert_eq!(second.snapshot().can_undo, before.can_undo);
    assert_eq!(second.snapshot().undo_label, before.undo_label);
}

/// A session on the project at `project` whose node carries the `Game.Health`
/// script, which names `icon` and a documentation page.
fn session_with_script_icon(project: &std::path::Path, icon: &str) -> EditorSession {
    let mut state = EditorState::default();
    state.set_project("Inspector", project.to_str().unwrap(), "Loaded");
    let mut health = crate::state::ScriptBehaviorEntry::managed(
        "Game.Health",
        "Health",
        1,
        0,
        crate::state::ScriptDimension::General,
    )
    .unwrap();
    health.descriptor.icon = Some(icon.to_string());
    health.descriptor.help_url = Some("https://docs.example.com/health".to_string());
    state.set_script_behavior_manifest(vec![health], None);
    let mut node = Node::new("a", "A");
    node.scripts.insert(
        "Game.Health".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::new()),
    );
    state.set_nodes(vec![node]);
    state.select_node("a");
    EditorSession::from_state(state)
}

/// The icon path and help URL the script's section header carries.
fn script_header_links(session: &EditorSession) -> (String, String) {
    let header = panel(session)
        .rows
        .into_iter()
        .find(|row| row.editor_kind == "section-header" && row.component == "Game.Health")
        .expect("the script's section header");
    (header.icon_path, header.help_url)
}

fn icon_warnings(session: &EditorSession) -> Vec<String> {
    session
        .snapshot()
        .console_entries
        .into_iter()
        .filter(|entry| {
            entry.level == crate::state::ConsoleLevel::Warn && entry.message.contains("icon")
        })
        .map(|entry| entry.message)
        .collect()
}

#[test]
fn script_header_row_shows_icon_and_help_link() {
    let project = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(project.path().join("assets/icons")).unwrap();
    std::fs::write(project.path().join("assets/icons/health.png"), b"png").unwrap();
    let session = session_with_script_icon(project.path(), "assets/icons/health.png");

    assert_eq!(
        script_header_links(&session),
        (
            "assets/icons/health.png".to_string(),
            "https://docs.example.com/health".to_string()
        )
    );
    assert_eq!(icon_warnings(&session), Vec::<String>::new());
}

#[test]
fn a_missing_script_icon_warns_and_shows_the_default() {
    let project = tempfile::tempdir().unwrap();
    let session = session_with_script_icon(project.path(), "assets/icons/missing.png");

    assert_eq!(
        script_header_links(&session),
        (String::new(), "https://docs.example.com/health".to_string())
    );
    let warnings = icon_warnings(&session);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(
        warnings[0].contains("script://GameAssembly/Game.Health")
            && warnings[0].contains("assets/icons/missing.png"),
        "{warnings:?}"
    );
}

const SLIDER: &str = "script://GameAssembly/Game.RangeSliderAttribute";

/// A session whose node carries the `Game.Health` script: its `Range` field
/// carries the project's `RangeSlider` attribute and its `Speed` field none.
fn session_with_slider_field() -> EditorSession {
    let field = |name: &str| {
        let mut field =
            acacia_api_desc::FieldDescriptor::new(name, acacia_api_desc::FieldType::F32);
        field.display_name = name.to_string();
        field
    };
    let mut range = field("Range");
    range.attributes.push(acacia_api_desc::FieldAttribute {
        name: SLIDER.to_string(),
        arguments: serde_json::json!({ "min": 0.0, "max": 90.0 }),
    });
    let mut health = crate::state::ScriptBehaviorEntry::managed(
        "Game.Health",
        "Health",
        1,
        0,
        crate::state::ScriptDimension::General,
    )
    .unwrap();
    health.descriptor.fields = vec![range, field("Speed")];
    let mut state = EditorState::default();
    state.set_project("Inspector", "/tmp/inspector-field-drawer", "Loaded");
    state.set_script_behavior_manifest(vec![health], None);
    let mut node = Node::new("a", "A");
    node.scripts.insert(
        "Game.Health".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::new()),
    );
    state.set_nodes(vec![node]);
    state.select_node("a");
    EditorSession::from_state(state)
}

/// The rows of the Health section below its header, as (kind, field key,
/// key, label, value).
fn health_rows(session: &EditorSession) -> Vec<(String, String, String, String, String)> {
    panel(session)
        .rows
        .into_iter()
        .filter(|row| row.component == "Game.Health" && row.editor_kind != "section-header")
        .map(|row| (row.editor_kind, row.field_key, row.key, row.name, row.value))
        .collect()
}

/// A field carrying an attribute a `FieldDrawer` draws is a section of its
/// own, and the GUI the drawer builds for it shows in place of the field's
/// row; a GUI without a document leaves the row.
#[test]
fn field_drawer_replaces_the_row_for_its_attribute() {
    use crate::presentation::inspector::component_gui_row_key;
    use crate::session::{ComponentEditorGui, ComponentEditorSection, DrawnField};

    let mut session = session_with_slider_field();
    assert!(
        session.component_editor_sections().is_empty(),
        "no drawer draws the slider yet"
    );
    let defaults = health_rows(&session);
    assert_eq!(
        defaults
            .iter()
            .map(|(_, field, ..)| field.as_str())
            .collect::<Vec<_>>(),
        ["", "Range", "Speed"],
        "the Script row, then the fields"
    );

    session.replace_field_drawers([SLIDER.to_string()]);
    let section = ComponentEditorSection {
        node_id: "a".to_string(),
        component_type: "script://GameAssembly/Game.Health".to_string(),
        field: Some(DrawnField {
            path: "Range".to_string(),
            label: "Range".to_string(),
            attribute: SLIDER.to_string(),
            arguments: serde_json::json!({ "min": 0.0, "max": 90.0 }),
        }),
    };
    assert_eq!(
        session.component_editor_sections(),
        std::slice::from_ref(&section)
    );
    assert_eq!(
        section.id(),
        "field-drawer:a|script://GameAssembly/Game.Health|Range"
    );

    let mut show = |document: Option<&str>| {
        session.set_component_editor_guis(vec![ComponentEditorGui {
            section: section.clone(),
            document: document.map(str::to_string),
            default_fields: None,
            instance: 1,
        }]);
        health_rows(&session)
    };
    let drawn = show(Some("assets/editor/RangeSlider.html"));
    assert_eq!(
        drawn,
        [
            defaults[0].clone(),
            (
                "component-gui".to_string(),
                section.id(),
                component_gui_row_key(&section.id()),
                "Range".to_string(),
                "assets/editor/RangeSlider.html".to_string(),
            ),
            defaults[2].clone(),
        ]
    );
    assert_eq!(
        show(None),
        defaults,
        "a GUI without a document keeps the row"
    );

    session.replace_field_drawers(Vec::new());
    assert!(session.component_editor_sections().is_empty());
    assert!(session.component_editor_guis().is_empty());
    assert_eq!(health_rows(&session), defaults);
}
