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
            .edit_inspector_field(&stale, InspectorFieldEdit::Channel { index: 0, value: "9" })
            .is_success()
    );
    let stamp = position_stamp(&session);
    assert!(
        session
            .edit_inspector_field(&stamp, InspectorFieldEdit::Channel { index: 2, value: "10" })
            .is_success()
    );
    let position = |session: &EditorSession| {
        session
            .snapshot()
            .nodes
            .iter()
            .find(|node| node.id == "a")
            .cloned()
            .unwrap()
            .transform_3d_shape()
            .unwrap()
            .0
    };
    assert_eq!(position(&session), [4.0, 5.0, 10.0]);
    session.undo();
    assert_eq!(position(&session), [4.0, 5.0, 6.0]);
}

/// A field that declares no default shows no channels until it is set, so the
/// ones not typed start where the type does: at zero, a colour opaque and a
/// quaternion at no rotation.
#[test]
fn one_channel_typed_into_an_unset_field_sets_the_whole_value() {
    use acacia_api_desc::{ComponentCategory, ComponentClassification, ComponentDimension, DescriptorKey, FieldType};
    let cases = [
        ("uv", FieldType::Vec2, vec![0.0, 7.0]),
        ("size", FieldType::Vec3, vec![0.0, 7.0, 0.0]),
        ("bounds", FieldType::Vec4, vec![0.0, 7.0, 0.0, 0.0]),
        ("tint", FieldType::Color, vec![0.0, 7.0, 0.0, 1.0]),
        ("facing", FieldType::Quat, vec![0.0, 7.0, 0.0, 1.0]),
    ];
    let mut descriptor = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("acacia.test.Unset").unwrap(),
        "Unset",
        "Unset",
        ComponentCategory::Custom("test".into()),
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    for (field, ty, _) in &cases {
        descriptor
            .fields
            .push(acacia_api_desc::field_descriptor!(*field, *field, ty.clone()));
    }
    let mut manifest = acacia_api_manifest::DescriptorManifest::new();
    manifest.components.push(descriptor);
    let mut session = session("/tmp/inspector-unset-channels");
    session.set_component_manifest(manifest);
    assert!(session.attach_component_to_node("a", "Unset").is_success());

    for (field, _, expected) in cases {
        let snapshot = session.snapshot();
        let row = InspectorPanel::from_snapshot(&snapshot, &AssetStructurePanel::from_snapshot(&snapshot))
            .rows
            .into_iter()
            .find(|row| row.field_key == field)
            .unwrap();
        assert_eq!(row.value_y, "", "{field}");
        let edited = session.edit_inspector_field(&row.stamp, InspectorFieldEdit::Channel { index: 1, value: "7" });
        assert!(edited.is_success(), "{field}: {}", edited.message);
        let node = session
            .snapshot()
            .nodes
            .iter()
            .find(|node| node.id == "a")
            .cloned()
            .unwrap();
        let stored: Vec<f64> = node.components["Unset"][field]
            .as_array()
            .unwrap()
            .iter()
            .map(|channel| channel.as_float().unwrap())
            .collect();
        assert_eq!(stored, expected, "{field}");
    }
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
    assert!(session.rename_inspector_target(&original, "Renamed").is_success());
    assert!(!session.rename_inspector_target(&original, "Stale").is_success());
    let snapshot = session.snapshot();
    assert_eq!(
        snapshot.nodes.iter().find(|node| node.id == "a").unwrap().name,
        "Renamed"
    );
    assert_eq!(snapshot.nodes.iter().find(|node| node.id == "b").unwrap().name, "B");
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
    assert!(!session.set_inspector_asset_labels(&stamp, "stale").is_success());
    assert_eq!(panel(&session).target.asset_labels, "item, locked");
    let stamp = panel(&session).target.stamp;
    assert!(session.rename_inspector_target(&stamp, "renamed.txt").is_success());
    assert!(root.join("assets/renamed.txt").is_file());
    assert!(!root.join("assets/first.txt").exists());
    assert_eq!(
        std::fs::read_to_string(root.join("assets/second.txt")).unwrap(),
        "second.txt"
    );
    let snapshot = session.snapshot();
    let other = snapshot.assets.iter().find(|asset| asset.id == second).unwrap();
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
    assert!(!snapshot.nodes.iter().find(|node| node.id == "a").unwrap().active);
    assert!(snapshot.nodes.iter().find(|node| node.id == "b").unwrap().active);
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
    let mut health =
        crate::state::ScriptBehaviorEntry::managed("Game.Health", "Health", 1, 0, crate::state::NodeDimension::General)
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
        .iter()
        .filter(|entry| entry.level == crate::state::ConsoleLevel::Warn && entry.message.contains("icon"))
        .map(|entry| entry.message.clone())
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
        warnings[0].contains("script://GameAssembly/Game.Health") && warnings[0].contains("assets/icons/missing.png"),
        "{warnings:?}"
    );
}

const SLIDER: &str = "script://GameAssembly/Game.RangeSliderAttribute";

/// A session whose node carries the `Game.Health` script: its `Range` field
/// carries the project's `RangeSlider` attribute and its `Speed` field none.
fn session_with_slider_field() -> EditorSession {
    let field = |name: &str| {
        let mut field = acacia_api_desc::FieldDescriptor::new(name, acacia_api_desc::FieldType::F32);
        field.display_name = name.to_string();
        field
    };
    let mut range = field("Range");
    range.attributes.push(acacia_api_desc::FieldAttribute {
        name: SLIDER.to_string(),
        arguments: serde_json::json!({ "min": 0.0, "max": 90.0 }),
    });
    let mut health =
        crate::state::ScriptBehaviorEntry::managed("Game.Health", "Health", 1, 0, crate::state::NodeDimension::General)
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
        defaults.iter().map(|(_, field, ..)| field.as_str()).collect::<Vec<_>>(),
        ["", "Range", "Speed"],
        "the Script row, then the fields"
    );

    session.replace_field_drawers([(SLIDER.to_string(), false)]);
    let section = ComponentEditorSection {
        node_id: "a".to_string(),
        node_ids: vec!["a".to_string()],
        component_type: "script://GameAssembly/Game.Health".to_string(),
        field: Some(DrawnField {
            path: "Range".to_string(),
            label: "Range".to_string(),
            attribute: SLIDER.to_string(),
            arguments: serde_json::json!({ "min": 0.0, "max": 90.0 }),
        }),
    };
    assert_eq!(session.component_editor_sections(), std::slice::from_ref(&section));
    assert_eq!(section.id(), "field-drawer:a|script://GameAssembly/Game.Health|Range");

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
    assert_eq!(show(None), defaults, "a GUI without a document keeps the row");

    session.replace_field_drawers(Vec::new());
    assert!(session.component_editor_sections().is_empty());
    assert!(session.component_editor_guis().is_empty());
    assert_eq!(health_rows(&session), defaults);
}

fn multi_component_manifest() -> acacia_api_manifest::DescriptorManifest {
    use acacia_api_desc::{
        ComponentCategory, ComponentClassification, ComponentDimension, DescriptorKey, DescriptorValue, FieldType,
    };

    let mut shared = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("acacia.test.Shared").unwrap(),
        "Shared",
        "Shared",
        ComponentCategory::Custom("test".into()),
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    let mut count = acacia_api_desc::field_descriptor!("count", "Count", FieldType::I64);
    count.default_value = Some(DescriptorValue::new(1));
    let mut mode = acacia_api_desc::field_descriptor!(
        "mode",
        "Mode",
        FieldType::Enum {
            variants: vec!["One".into(), "Two".into()],
            values: Vec::new(),
        }
    );
    mode.default_value = Some(DescriptorValue::new("One"));
    let mut offset = acacia_api_desc::field_descriptor!("offset", "Offset", FieldType::Vec3);
    offset.default_value = Some(DescriptorValue::new(serde_json::json!([0.0, 0.0, 0.0])));
    shared.fields = vec![count, mode, offset];

    let only_a = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("acacia.test.OnlyA").unwrap(),
        "OnlyA",
        "Only A",
        ComponentCategory::Custom("test".into()),
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    let only_b = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("acacia.test.OnlyB").unwrap(),
        "OnlyB",
        "Only B",
        ComponentCategory::Custom("test".into()),
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    let extra = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("acacia.test.Extra").unwrap(),
        "Extra",
        "Extra",
        ComponentCategory::Custom("test".into()),
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );

    let mut manifest = acacia_api_manifest::DescriptorManifest::new();
    manifest.components = vec![shared, only_a, only_b, extra];
    manifest
}

#[test]
fn multi_select_shows_shared_components_mixed_values_and_edits_all_in_one_undo_step() {
    let mut state = EditorState::default();
    state.set_project("Multi", "/tmp/inspector-multi", "Loaded");
    state.set_component_manifest(multi_component_manifest());
    state.set_nodes(vec![Node::new("a", "A"), Node::new("b", "B")]);
    let mut session = EditorSession::from_state(state);

    assert!(session.attach_component_to_node("a", "Shared").is_success());
    assert!(session.attach_component_to_node("b", "Shared").is_success());
    assert!(session.attach_component_to_node("a", "OnlyA").is_success());
    assert!(session.attach_component_to_node("b", "OnlyB").is_success());
    assert!(
        session
            .set_node_component_field("a", "Shared", "count", "10")
            .is_success()
    );
    assert!(
        session
            .set_node_component_field("b", "Shared", "count", "20")
            .is_success()
    );
    assert!(
        session
            .set_node_component_field("a", "Shared", "offset", "1, 5, 3")
            .is_success()
    );
    assert!(
        session
            .set_node_component_field("b", "Shared", "offset", "9, 5, 30")
            .is_success()
    );

    session.select_nodes(&["a".to_string(), "b".to_string()]);
    let p = panel(&session);
    assert!(p.rows.iter().any(|row| row.component == "Shared"));
    assert!(!p.rows.iter().any(|row| row.component == "OnlyA"));
    assert!(!p.rows.iter().any(|row| row.component == "OnlyB"));

    let count_row = p
        .rows
        .iter()
        .find(|row| row.component == "Shared" && row.field_key == "count")
        .unwrap();
    assert!(count_row.editable);
    assert_eq!(count_row.value, "-");

    let mode_row = p
        .rows
        .iter()
        .find(|row| row.component == "Shared" && row.field_key == "mode")
        .unwrap();
    assert!(mode_row.editable);
    assert_eq!(mode_row.value, "One");

    let offset_row = p
        .rows
        .iter()
        .find(|row| row.component == "Shared" && row.field_key == "offset")
        .unwrap();
    assert!(offset_row.editable);
    assert_eq!(
        (
            offset_row.value_x.as_str(),
            offset_row.value_y.as_str(),
            offset_row.value_z.as_str()
        ),
        ("-", "5.000", "-")
    );

    // Edit mixed scalar across both targets in one undo step.
    let result = session.edit_inspector_field(&count_row.stamp, InspectorFieldEdit::Value("42"));
    assert!(result.is_success(), "{}", result.message);
    let read_count = |session: &EditorSession, id: &str| {
        session
            .snapshot()
            .nodes
            .iter()
            .find(|node| node.id == id)
            .cloned()
            .unwrap()
            .components["Shared"]["count"]
            .as_integer()
    };
    assert_eq!(read_count(&session, "a"), Some(42));
    assert_eq!(read_count(&session, "b"), Some(42));
    assert_eq!(session.snapshot().selected_node_ids, vec!["a", "b"]);

    assert!(session.undo().is_success());
    assert_eq!(read_count(&session, "a"), Some(10));
    assert_eq!(read_count(&session, "b"), Some(20));
    assert_eq!(session.snapshot().selected_node_ids, vec!["a", "b"]);

    // Edit one channel of a vector while preserving differing channels on each node.
    let offset_stamp = panel(&session)
        .rows
        .into_iter()
        .find(|row| row.component == "Shared" && row.field_key == "offset")
        .unwrap()
        .stamp;
    let result = session.edit_inspector_field(&offset_stamp, InspectorFieldEdit::Channel { index: 0, value: "7" });
    assert!(result.is_success(), "{}", result.message);
    let read_offset = |session: &EditorSession, id: &str| {
        session
            .snapshot()
            .nodes
            .iter()
            .find(|node| node.id == id)
            .cloned()
            .unwrap()
            .components["Shared"]["offset"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_float().unwrap())
            .collect::<Vec<_>>()
    };
    assert_eq!(read_offset(&session, "a"), vec![7.0, 5.0, 3.0]);
    assert_eq!(read_offset(&session, "b"), vec![7.0, 5.0, 30.0]);
    assert!(session.undo().is_success());
    assert_eq!(read_offset(&session, "a"), vec![1.0, 5.0, 3.0]);
    assert_eq!(read_offset(&session, "b"), vec![9.0, 5.0, 30.0]);

    // Add Component attaches to every selected node in one undo step.
    let snapshot = session.snapshot();
    let options = crate::presentation::options::component_options(&snapshot, "");
    assert!(options.iter().any(|opt| opt.value == "Extra"));
    assert!(options.iter().any(|opt| opt.value == "OnlyA"));
    assert!(!options.iter().any(|opt| opt.value == "Shared"));
    let target_stamp = panel(&session).target.stamp;
    let attach = session.act_on_inspector_node(&target_stamp, InspectorNodeAction::AttachComponent("Extra"));
    assert!(attach.is_success(), "{}", attach.message);
    let has_extra = |session: &EditorSession, id: &str| {
        session
            .snapshot()
            .nodes
            .iter()
            .find(|node| node.id == id)
            .cloned()
            .unwrap()
            .components
            .contains_key("Extra")
    };
    assert!(has_extra(&session, "a"));
    assert!(has_extra(&session, "b"));
    assert_eq!(session.snapshot().selected_node_ids, vec!["a", "b"]);

    assert!(session.undo().is_success());
    assert!(!has_extra(&session, "a"));
    assert!(!has_extra(&session, "b"));
    assert_eq!(session.snapshot().selected_node_ids, vec!["a", "b"]);
}

#[test]
fn multi_select_keeps_non_opted_in_custom_component_editor_and_field_drawer_readonly() {
    let session = session_with_slider_field();
    let mut second = Node::new("b", "B");
    second.scripts.insert(
        "Game.Health".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::new()),
    );
    let first = session
        .snapshot()
        .nodes
        .iter()
        .next()
        .map(|node| (**node).clone())
        .unwrap();
    let mut state = EditorState::default();
    state.set_project("Drawers", "/tmp/inspector-multi-drawers", "Loaded");
    state.set_script_behavior_manifest(session.snapshot().script_behaviors, None);
    state.set_nodes(vec![first, second]);
    let mut session = EditorSession::from_state(state);
    session.select_nodes(&["a".to_string(), "b".to_string()]);

    // A non-opted-in FieldDrawer leaves only its attributed field read-only.
    session.replace_field_drawers([(SLIDER.to_string(), false)]);
    assert!(session.component_editor_sections().is_empty());
    let p = panel(&session);
    let range_row = p.rows.iter().find(|row| row.field_key == "Range").unwrap();
    let speed_row = p.rows.iter().find(|row| row.field_key == "Speed").unwrap();
    assert!(!range_row.editable, "attributed field with drawer stays read-only");
    assert!(speed_row.editable, "plain sibling field remains multi-editable");
    assert!(
        !session
            .edit_inspector_field(&range_row.stamp, InspectorFieldEdit::Value("12"))
            .is_success()
    );
    assert!(
        session
            .edit_inspector_field(&speed_row.stamp, InspectorFieldEdit::Value("9"))
            .is_success()
    );

    // A non-opted-in ComponentEditor marks every field in its section read-only
    // and says why below the Script row.
    session.replace_field_drawers(Vec::new());
    session.replace_component_editors([("script://GameAssembly/Game.Health".to_string(), false)], None);
    assert!(session.component_editor_sections().is_empty());
    assert_eq!(
        health_rows(&session)
            .iter()
            .map(|(_, field, _, label, _)| (field.as_str(), label.as_str()))
            .collect::<Vec<_>>(),
        [
            ("", "Script"),
            ("", "Multi-object editing is not supported by this custom editor."),
            ("Range", "Range"),
            ("Speed", "Speed"),
        ]
    );
    let p = panel(&session);
    for key in ["Range", "Speed"] {
        let row = p.rows.iter().find(|row| row.field_key == key).unwrap();
        assert!(!row.editable, "ComponentEditor field {key} must be read-only");
        assert!(
            !session
                .edit_inspector_field(&row.stamp, InspectorFieldEdit::Value("5"))
                .is_success()
        );
    }
}

/// Under multi-selection, a field drawer or component editor that supports
/// multi-edit gets a section on every selected node, and the fields it draws
/// or the default rows it brings back stay editable. A drawer inside an
/// editor that does not support it stays off with the editor's rows.
#[test]
fn multi_select_mounts_opted_in_custom_component_editors_and_field_drawers_on_every_node() {
    use crate::session::{ComponentEditorSection, DrawnField};
    let session = session_with_slider_field();
    let mut second = Node::new("b", "B");
    second.scripts.insert(
        "Game.Health".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::new()),
    );
    let first = session
        .snapshot()
        .nodes
        .iter()
        .next()
        .map(|node| (**node).clone())
        .unwrap();
    let mut state = EditorState::default();
    state.set_project("Drawers", "/tmp/inspector-multi-drawers", "Loaded");
    state.set_script_behavior_manifest(session.snapshot().script_behaviors, None);
    state.set_nodes(vec![first, second]);
    let mut session = EditorSession::from_state(state);
    session.select_nodes(&["b".to_string(), "a".to_string()]);
    let section = |field: Option<DrawnField>| ComponentEditorSection {
        node_id: "b".to_string(),
        node_ids: vec!["b".to_string(), "a".to_string()],
        component_type: "script://GameAssembly/Game.Health".to_string(),
        field,
    };
    let drawn = section(Some(DrawnField {
        path: "Range".to_string(),
        label: "Range".to_string(),
        attribute: SLIDER.to_string(),
        arguments: serde_json::json!({ "min": 0.0, "max": 90.0 }),
    }));
    let editable = |session: &EditorSession| {
        panel(session)
            .rows
            .into_iter()
            .filter(|row| row.component == "Game.Health" && row.editor_kind != "section-header")
            .filter(|row| !row.field_key.is_empty())
            .map(|row| (row.field_key, row.editable))
            .collect::<Vec<_>>()
    };
    let all_editable = [("Range".to_string(), true), ("Speed".to_string(), true)];

    session.replace_field_drawers([(SLIDER.to_string(), true)]);
    assert_eq!(session.component_editor_sections(), std::slice::from_ref(&drawn));
    assert_eq!(editable(&session), all_editable);

    let health = "script://GameAssembly/Game.Health".to_string();
    session.replace_component_editors([(health.clone(), true)], None);
    assert_eq!(session.component_editor_sections(), [section(None), drawn.clone()]);
    assert_eq!(editable(&session), all_editable);
    assert!(
        health_rows(&session)
            .iter()
            .all(|(.., label, _)| !label.starts_with("Multi-object"))
    );

    session.replace_component_editors([(health, false)], None);
    assert!(session.component_editor_sections().is_empty());
    assert_eq!(
        editable(&session),
        [("Range".to_string(), false), ("Speed".to_string(), false)]
    );

    session.select_node("a");
    session.replace_field_drawers([(SLIDER.to_string(), false)]);
    assert_eq!(
        session.component_editor_sections().len(),
        2,
        "one node mounts every editor and drawer"
    );
}

#[test]
fn inspect_query_intersects_shared_components_by_descriptor_identity_and_reads_every_target() {
    use crate::host::EditorHost;
    use acacia_editor_protocol::{EditorHostRequest, EditorHostValue};

    let mut state = EditorState::default();
    state.set_project("InspectMulti", "/tmp/inspect-multi", "Loaded");
    state.set_component_manifest(multi_component_manifest());

    let mut a = Node::new("a", "A");
    let mut a_shared = acacia_binary::Table::new();
    a_shared.insert("count".into(), acacia_binary::Value::Integer(10));
    a_shared.insert("mode".into(), acacia_binary::Value::String("One".into()));
    a.components
        .insert("Shared".into(), acacia_binary::Value::Table(a_shared));
    a.components
        .insert("OnlyA".into(), acacia_binary::Value::Table(acacia_binary::Table::new()));

    let mut b = Node::new("b", "B");
    let mut b_shared = acacia_binary::Table::new();
    b_shared.insert("count".into(), acacia_binary::Value::Integer(20));
    b_shared.insert("mode".into(), acacia_binary::Value::String("One".into()));
    // Keyed by descriptor key rather than display/short name to prove matching
    // uses descriptor identity across targets.
    b.components
        .insert("acacia.test.Shared".into(), acacia_binary::Value::Table(b_shared));
    b.components
        .insert("OnlyB".into(), acacia_binary::Value::Table(acacia_binary::Table::new()));

    state.set_nodes(vec![a, b]);
    let mut session = EditorSession::from_state(state);
    let host = EditorHost::new();
    let response = host.dispatch(
        &mut session,
        EditorHostRequest::new("Acacia.Editor.Session.Inspector.Inspect").with_argument(
            "nodes",
            EditorHostValue::List(vec![
                EditorHostValue::String("a".into()),
                EditorHostValue::String("b".into()),
            ]),
        ),
    );
    assert!(response.error.is_none(), "{:?}", response.error);
    let value = response.value.unwrap();
    let EditorHostValue::Object(root) = value else {
        panic!("expected object");
    };
    let EditorHostValue::List(components) = root.get("components").unwrap() else {
        panic!("expected component list");
    };
    assert_eq!(components.len(), 1, "only the shared component should appear");
    let EditorHostValue::Object(shared) = &components[0] else {
        panic!("expected component object");
    };
    let EditorHostValue::List(properties) = shared.get("properties").unwrap() else {
        panic!("expected properties list");
    };
    let prop = |path: &str| {
        properties
            .iter()
            .find_map(|entry| {
                let EditorHostValue::Object(obj) = entry else {
                    return None;
                };
                let EditorHostValue::Object(schema) = obj.get("schema")? else {
                    return None;
                };
                (schema.get("path") == Some(&EditorHostValue::String(path.into()))).then_some(obj)
            })
            .unwrap()
    };
    assert_eq!(
        prop("count").get("hasMultipleValues"),
        Some(&EditorHostValue::Bool(true))
    );
    assert_eq!(
        prop("mode").get("hasMultipleValues"),
        Some(&EditorHostValue::Bool(false))
    );
}

#[test]
fn multi_select_collapses_differing_comma_text_fields_without_splitting_channels() {
    let mut descriptor = acacia_api_desc::component_descriptor!(
        acacia_api_desc::DescriptorKey::new("acacia.test.TextHost").unwrap(),
        "TextHost",
        "Text Host",
        acacia_api_desc::ComponentCategory::Custom("test".into()),
        acacia_api_desc::ComponentClassification::authoring(),
        acacia_api_desc::ComponentDimension::Any,
    );
    descriptor.fields.push(acacia_api_desc::field_descriptor!(
        "label",
        "Label",
        acacia_api_desc::FieldType::String
    ));
    let mut manifest = acacia_api_manifest::DescriptorManifest::new();
    manifest.components = vec![descriptor];
    let mut state = EditorState::default();
    state.set_project("MultiText", "/tmp/inspector-multi-text", "Loaded");
    state.set_component_manifest(manifest);
    state.set_nodes(vec![Node::new("a", "A"), Node::new("b", "B")]);
    let mut session = EditorSession::from_state(state);

    assert!(session.attach_component_to_node("a", "TextHost").is_success());
    assert!(session.attach_component_to_node("b", "TextHost").is_success());
    assert!(
        session
            .set_node_component_field("a", "TextHost", "label", "alpha, beta")
            .is_success()
    );
    assert!(
        session
            .set_node_component_field("b", "TextHost", "label", "alpha, gamma")
            .is_success()
    );

    session.select_nodes(&["a".to_string(), "b".to_string()]);
    let label_row = panel(&session)
        .rows
        .into_iter()
        .find(|row| row.component == "TextHost" && row.field_key == "label")
        .unwrap();
    assert_eq!(label_row.value, "-");
}
