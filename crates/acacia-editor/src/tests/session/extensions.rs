use super::*;
use crate::presentation::asset_structure::AssetStructurePanel;
use crate::presentation::inspector::{InspectorPanel, component_gui_row_key};
use crate::session::{ComponentEditorGui, ComponentEditorSection, DefaultFields};
use acacia_core::{Aabb3D, Vector3};
use std::sync::{Arc, Mutex};
use uuid::Uuid;

const TURRET: &str = "script://GameAssembly/Game.Turret";

/// A `ComponentEditor<Turret>` that seeds `Count` on attach, refuses a
/// negative count, clamps one above ten through a fix, keeps `Doubled` at
/// twice the count, and frames a turret with a positive count by a box
/// `Count` high.
#[derive(Debug, Default)]
struct TurretEditor {
    calls: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    key: Option<&'static str>,
}

impl ComponentEditorHooks for TurretEditor {
    fn run(
        &mut self,
        hook: ComponentEditorHook<'_>,
        target: &ComponentEditorTarget<'_>,
    ) -> Result<ComponentEditorOutcome, ComponentEditorHookError> {
        assert_eq!(target.component_type, self.key.unwrap_or(TURRET));
        let count = target
            .values
            .get("Count")
            .and_then(acacia_binary::Value::as_integer)
            .unwrap();
        let edit = |path: &str, value: i64| ComponentFieldEdit {
            path: path.to_string(),
            value: crate::session::ComponentFieldEditValue::Text(value.to_string()),
        };
        let mut outcome = ComponentEditorOutcome::default();
        let call = match hook {
            ComponentEditorHook::Added => {
                outcome.edits.push(edit("Count", 5));
                format!("added {count}")
            }
            ComponentEditorHook::Validate { changed } => {
                if count < 0 {
                    outcome.refusal = Some(ComponentEditorRefusal {
                        message: "Count must not be negative.".to_string(),
                        fixed: false,
                    });
                } else if count > 10 {
                    outcome.edits.push(edit("Count", 10));
                    outcome.refusal = Some(ComponentEditorRefusal {
                        message: "Count is at most 10.".to_string(),
                        fixed: true,
                    });
                }
                format!("validate {changed} {count}")
            }
            ComponentEditorHook::Changed { changed } => {
                outcome.edits.push(edit("Doubled", count * 2));
                format!("changed {changed} {count}")
            }
            ComponentEditorHook::FrameBounds => {
                outcome.frame_bounds = (count > 0).then(|| {
                    Aabb3D::from_center_half_extents(
                        Vector3::new(0.0, count as f32 / 2.0, 0.0),
                        Vector3::new(0.5, count as f32 / 2.0, 0.5),
                    )
                });
                format!("frame {count}")
            }
        };
        self.calls.lock().unwrap().push(call);
        Ok(outcome)
    }
}

/// The Turret script, whose `Count` defaults to 1 and `Doubled` to 2.
fn turret_behavior() -> crate::state::ScriptBehaviorEntry {
    let field = |name: &str, default: i64| {
        let mut field = acacia_api_desc::FieldDescriptor::new(name, FieldType::I32);
        field.display_name = name.to_string();
        field.default_value = Some(acacia_api_desc::DescriptorValue(default.into()));
        field
    };
    let mut turret =
        crate::state::ScriptBehaviorEntry::managed("Game.Turret", "Turret", 1, 0, crate::state::NodeDimension::General)
            .unwrap();
    turret.descriptor.fields = vec![field("Count", 1), field("Doubled", 2)];
    turret
}

fn turret_session(attached: bool) -> (EditorSession, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    let mut state = EditorState::default();
    state.set_project("Turret", "/tmp/component-editor", "Loaded");
    state.set_script_behavior_manifest(vec![turret_behavior()], None);
    let mut nodes = vec![Node::new("a", "A"), Node::new("b", "B")];
    if attached {
        let table: acacia_binary::Table = [("Count", 1), ("Doubled", 2)]
            .into_iter()
            .map(|(name, value)| (name.to_string(), acacia_binary::Value::Integer(value)))
            .collect();
        for node in &mut nodes {
            node.scripts
                .insert("Game.Turret".to_string(), acacia_binary::Value::Table(table.clone()));
        }
    }
    state.set_nodes(nodes);
    state.select_node("a");
    let mut session = EditorSession::from_state(state);
    let editor = TurretEditor::default();
    let calls = editor.calls.clone();
    session.replace_component_editors([(TURRET.to_string(), false)], Some(Box::new(editor)));
    (session, calls)
}

fn turret_field(session: &EditorSession, field: &str) -> Option<i64> {
    session
        .snapshot()
        .nodes
        .iter()
        .find(|node| node.id == "a")?
        .scripts
        .get("Game.Turret")?
        .get(field)?
        .as_integer()
}

/// Whether the only undo step left is the setup's selection of the node.
fn only_the_selection_is_undoable(session: &EditorSession) -> bool {
    session.snapshot().undo_label == "Select node A"
}

fn turret_row_stamp(session: &EditorSession, field: &str) -> String {
    let snapshot = session.snapshot();
    InspectorPanel::from_snapshot(&snapshot, &AssetStructurePanel::from_snapshot(&snapshot))
        .rows
        .into_iter()
        .find(|row| row.script && row.field_key == field)
        .unwrap()
        .stamp
}

#[test]
fn on_added_runs_inside_the_attach_undo_step() {
    let (mut session, calls) = turret_session(false);
    let snapshot = session.snapshot();
    let stamp = InspectorPanel::from_snapshot(&snapshot, &AssetStructurePanel::from_snapshot(&snapshot))
        .target
        .stamp;

    let result = session.act_on_inspector_node(&stamp, InspectorNodeAction::AttachScript("Game.Turret"));

    assert!(result.is_success(), "{}", result.message);
    assert_eq!(*calls.lock().unwrap(), ["added 1"]);
    assert_eq!(turret_field(&session, "Count"), Some(5));
    session.undo();
    assert_eq!(turret_field(&session, "Count"), None);
    assert!(
        only_the_selection_is_undoable(&session),
        "the attach and OnAdded are one undo step"
    );
}

/// A script attached to a node instance's member, with what its editor's
/// OnAdded sets, is an override of the instance at the member's path.
#[test]
fn component_editor_set_on_an_instance_member_records_its_override_path() {
    let mut state = crate::state::tests::instance_with_moved_child();
    state.set_script_behavior_manifest(vec![turret_behavior()], None);
    let source = uuid::Uuid::from_u128(0x702);
    let member = acacia_node::remap_descendant_id(uuid::Uuid::from_u128(0xF02), source).to_string();
    let mut session = EditorSession::from_state(state);
    let editor = TurretEditor::default();
    let calls = editor.calls.clone();
    session.replace_component_editors([(TURRET.to_string(), false)], Some(Box::new(editor)));
    let undo_label = session.snapshot().undo_label;

    let result = session.attach_script_to_node(&member, "Game.Turret");

    assert!(result.is_success(), "{}", result.message);
    assert_eq!(*calls.lock().unwrap(), ["added 1"]);
    // What the world saves: the instance root's overrides.
    let count = |session: &EditorSession| {
        let world = session.to_node_file().unwrap();
        world.nodes[0]
            .overrides
            .as_ref()?
            .get("nodes")?
            .get(&source.to_string())?
            .get("scripts")?
            .get("Game.Turret")?
            .get("Count")?
            .as_integer()
    };
    assert_eq!(count(&session), Some(5));
    session.undo();
    assert_eq!(count(&session), None);
    assert_eq!(session.snapshot().undo_label, undo_label, "one undo step");
}

#[test]
fn validate_refuses_a_commit_and_on_changed_follows_an_accepted_one() {
    let (mut session, calls) = turret_session(true);

    let refused = session.edit_inspector_field(&turret_row_stamp(&session, "Count"), InspectorFieldEdit::Value("-1"));
    assert!(!refused.is_success());
    assert_eq!(refused.error_kind, Some(EditorCommandErrorKind::Validation));
    assert_eq!(turret_field(&session, "Count"), Some(1));
    assert!(
        only_the_selection_is_undoable(&session),
        "a refused commit leaves no undo step"
    );
    assert!(
        session
            .snapshot()
            .console_entries
            .iter()
            .any(|entry| entry.message.contains("Count must not be negative."))
    );
    assert_eq!(*calls.lock().unwrap(), ["validate Count -1"]);

    let accepted = session.edit_inspector_field(&turret_row_stamp(&session, "Count"), InspectorFieldEdit::Value("3"));
    assert!(accepted.is_success(), "{}", accepted.message);
    assert_eq!(turret_field(&session, "Count"), Some(3));
    assert_eq!(turret_field(&session, "Doubled"), Some(6));
    assert_eq!(calls.lock().unwrap()[1..], ["validate Count 3", "changed Count 3"]);
    session.undo();
    assert_eq!(turret_field(&session, "Count"), Some(1));
    assert_eq!(turret_field(&session, "Doubled"), Some(2));
    assert!(
        only_the_selection_is_undoable(&session),
        "the commit and OnChanged are one undo step"
    );

    let fixed = session.edit_inspector_field(&turret_row_stamp(&session, "Count"), InspectorFieldEdit::Value("50"));
    assert!(fixed.is_success(), "{}", fixed.message);
    assert_eq!(turret_field(&session, "Count"), Some(10));
    assert_eq!(turret_field(&session, "Doubled"), Some(20));
    assert_eq!(calls.lock().unwrap()[3..], ["validate Count 50", "changed Count 10"]);
}

/// The Turret section's rows, its header first, as (kind, field key, key,
/// editable).
fn turret_rows(session: &EditorSession) -> Vec<(String, String, String, bool)> {
    let snapshot = session.snapshot();
    InspectorPanel::from_snapshot(&snapshot, &AssetStructurePanel::from_snapshot(&snapshot))
        .rows
        .into_iter()
        .skip_while(|row| !(row.editor_kind == "section-header" && row.component == "Game.Turret"))
        .enumerate()
        .take_while(|(index, row)| {
            *index == 0 || !matches!(row.editor_kind.as_str(), "section-header" | "inspector-actions")
        })
        .map(|(_, row)| (row.editor_kind, row.field_key, row.key, row.editable))
        .collect()
}

#[test]
fn component_editor_gui_replaces_default_fields_for_its_type() {
    let (mut session, _) = turret_session(true);
    let section = ComponentEditorSection {
        node_id: "a".to_string(),
        node_ids: vec!["a".to_string()],
        component_type: TURRET.to_string(),
        field: None,
    };
    assert_eq!(session.component_editor_sections(), std::slice::from_ref(&section));
    let defaults = turret_rows(&session);
    assert_eq!(
        defaults
            .iter()
            .map(|(kind, field, ..)| (kind.as_str(), field.as_str()))
            .filter(|(kind, _)| *kind != "section-header")
            .map(|(_, field)| field)
            .collect::<Vec<_>>(),
        ["", "Count", "Doubled"],
        "the Script row, then the fields"
    );
    let gui_row = (
        "component-gui".to_string(),
        section.id(),
        component_gui_row_key(&section.id()),
        false,
    );
    let mut show = |document: Option<&str>, default_fields| {
        session.set_component_editor_guis(vec![ComponentEditorGui {
            section: section.clone(),
            document: document.map(str::to_string),
            default_fields,
            instance: 1,
        }]);
        turret_rows(&session)
    };

    let replaced = show(Some("assets/editor/Turret.html"), None);
    assert_eq!(replaced, [defaults[0].clone(), gui_row.clone()]);
    let after = show(Some("assets/editor/Turret.html"), Some(DefaultFields::AfterDocument));
    assert_eq!(after[..2], [defaults[0].clone(), gui_row.clone()]);
    assert_eq!(after[2..], defaults[1..]);
    let before = show(Some("assets/editor/Turret.html"), Some(DefaultFields::BeforeDocument));
    assert_eq!(before[..defaults.len()], defaults[..]);
    assert_eq!(&before[defaults.len()..], std::slice::from_ref(&gui_row));
    let rows_alone = show(None, Some(DefaultFields::AfterDocument));
    assert_eq!(rows_alone, defaults, "a GUI without a document shows the rows");

    show(Some("assets/editor/Turret.html"), None);
    session.select_nodes(&["a".to_string(), "b".to_string()]);
    assert!(session.component_editor_sections().is_empty());
    let refused = turret_rows(&session);
    assert!(
        refused.iter().all(|(kind, ..)| kind != "component-gui"),
        "several nodes show the default rows: {refused:?}"
    );
    assert!(
        refused
            .iter()
            .filter(|(kind, ..)| kind != "section-header")
            .all(|(.., editable)| !editable),
        "the default rows refuse a multi-object edit"
    );
    session.select_node("b");
    assert!(
        turret_rows(&session).iter().all(|(kind, ..)| kind != "component-gui"),
        "a GUI built for one node never shows for another"
    );
}

/// A locked Inspector keeps showing its node's sections while the selection
/// moves, so their editors stay enabled; unlocking shows the selection's.
#[test]
fn component_editor_sections_follow_the_locked_inspector() {
    let (mut session, _) = turret_session(true);
    let section = |node: &str| ComponentEditorSection {
        node_id: node.to_string(),
        node_ids: vec![node.to_string()],
        component_type: TURRET.to_string(),
        field: None,
    };
    assert!(session.set_inspector_locked(true).is_success());
    session.select_node("b");
    assert_eq!(session.component_editor_sections(), [section("a")]);
    session.select_nodes(&["a".to_string(), "b".to_string()]);
    assert_eq!(session.component_editor_sections(), [section("a")]);
    assert!(session.set_inspector_locked(false).is_success());
    assert!(session.component_editor_sections().is_empty());
    session.select_node("b");
    assert_eq!(session.component_editor_sections(), [section("b")]);
}

/// An editor that supports multi-edit shows its GUI on every selected node
/// that carries its component. The default rows it brings back stay
/// editable, and an edit through them runs the editor's hooks on each node
/// in one undo step that keeps the selection. A GUI built for one set of
/// nodes never shows for another.
#[test]
fn a_multi_edit_component_editor_shows_its_gui_and_edits_every_selected_node() {
    let (mut session, _) = turret_session(true);
    let editor = TurretEditor::default();
    let calls = editor.calls.clone();
    session.replace_component_editors([(TURRET.to_string(), true)], Some(Box::new(editor)));
    let both = ["a".to_string(), "b".to_string()];
    session.select_nodes(&both);
    let section = ComponentEditorSection {
        node_id: "a".to_string(),
        node_ids: both.to_vec(),
        component_type: TURRET.to_string(),
        field: None,
    };
    assert_eq!(session.component_editor_sections(), std::slice::from_ref(&section));
    session.set_component_editor_guis(vec![ComponentEditorGui {
        section: section.clone(),
        document: Some("assets/editor/Turret.html".to_string()),
        default_fields: Some(DefaultFields::AfterDocument),
        instance: 1,
    }]);
    let rows = turret_rows(&session);
    let gui_row = (
        "component-gui".to_string(),
        section.id(),
        component_gui_row_key(&section.id()),
        false,
    );
    assert!(rows.contains(&gui_row), "{rows:?}");
    assert_eq!(
        rows.iter()
            .filter(|row| **row != gui_row && row.0 != "section-header")
            .map(|(_, field, _, editable)| (field.as_str(), *editable))
            .collect::<Vec<_>>(),
        [("", false), ("Count", true), ("Doubled", true)],
        "the Script row, then the default rows, editable"
    );

    let field = |session: &EditorSession, node: &str, name: &str| {
        session
            .snapshot()
            .nodes
            .iter()
            .find(|candidate| candidate.id == node)?
            .scripts
            .get("Game.Turret")?
            .get(name)?
            .as_integer()
    };
    let turrets = |session: &EditorSession| {
        ["a", "b"].map(|node| {
            (
                field(session, node, "Count").unwrap(),
                field(session, node, "Doubled").unwrap(),
            )
        })
    };
    let head = session.undo_history_head();
    let edited = session.edit_inspector_field(&turret_row_stamp(&session, "Count"), InspectorFieldEdit::Value("4"));
    assert!(edited.is_success(), "{}", edited.message);
    assert_eq!(turrets(&session), [(4, 8), (4, 8)]);
    assert_eq!(
        *calls.lock().unwrap(),
        [
            "validate Count 4",
            "changed Count 4",
            "validate Count 4",
            "changed Count 4"
        ]
    );
    assert_eq!(session.snapshot().selected_node_ids, both);
    assert!(session.undo().is_success());
    assert_eq!(turrets(&session), [(1, 2), (1, 2)]);
    assert_eq!(session.undo_history_head().0, head.0, "the edit was one undo step");
    assert_eq!(session.snapshot().selected_node_ids, both);

    calls.lock().unwrap().clear();
    let refused = session.edit_inspector_field(&turret_row_stamp(&session, "Count"), InspectorFieldEdit::Value("-1"));
    assert!(!refused.is_success());
    assert_eq!(turrets(&session), [(1, 2), (1, 2)]);
    assert_eq!(
        session.undo_history_head().0,
        head.0,
        "a refused edit leaves no undo step"
    );
    assert_eq!(*calls.lock().unwrap(), ["validate Count -1"]);

    session.select_node("a");
    assert_eq!(
        session.component_editor_sections(),
        [ComponentEditorSection {
            node_ids: vec!["a".to_string()],
            ..section
        }]
    );
    assert!(
        turret_rows(&session).iter().all(|(kind, ..)| kind != "component-gui"),
        "the GUI built for both nodes does not show for one"
    );
}

/// Frame Selected asks the node's component editors for frame bounds and
/// takes them, editing nothing; a node whose editors give none, or that has
/// no editor, frames as before.
#[test]
fn component_editor_frame_bounds_come_from_the_nodes_editor() {
    let (mut session, calls) = turret_session(true);
    assert_eq!(
        session.component_editor_frame_bounds("a"),
        Some(Aabb3D::from_center_half_extents(
            Vector3::new(0.0, 0.5, 0.0),
            Vector3::splat(0.5),
        ))
    );
    assert!(only_the_selection_is_undoable(&session));
    let zero = session.edit_inspector_field(&turret_row_stamp(&session, "Count"), InspectorFieldEdit::Value("0"));
    assert!(zero.is_success(), "{}", zero.message);
    assert_eq!(session.component_editor_frame_bounds("a"), None);
    assert_eq!(
        session.component_editor_frame_bounds("b"),
        Some(Aabb3D::from_center_half_extents(
            Vector3::new(0.0, 0.5, 0.0),
            Vector3::splat(0.5),
        ))
    );
    assert_eq!(
        *calls.lock().unwrap(),
        ["frame 1", "validate Count 0", "changed Count 0", "frame 0", "frame 1"]
    );

    let (mut bare, bare_calls) = turret_session(false);
    assert_eq!(bare.component_editor_frame_bounds("a"), None);
    assert!(bare_calls.lock().unwrap().is_empty());
}

#[test]
fn rust_component_hooks_and_sections_use_the_declared_descriptor_key() {
    const KEY: &str = "script://Rust/game::Turret";
    let mut behavior = turret_behavior();
    behavior.descriptor.key = DescriptorKey::new(KEY).unwrap();
    let mut state = EditorState::default();
    state.set_script_behavior_manifest(vec![behavior], None);
    state.set_nodes(vec![Node::new("a", "A")]);
    state.select_node("a");
    let mut session = EditorSession::from_state(state);
    let editor = TurretEditor {
        key: Some(KEY),
        ..Default::default()
    };
    let calls = editor.calls.clone();
    session.replace_component_editors([(KEY.to_owned(), false)], Some(Box::new(editor)));
    let snapshot = session.snapshot();
    let stamp = InspectorPanel::from_snapshot(&snapshot, &AssetStructurePanel::from_snapshot(&snapshot))
        .target
        .stamp;
    let result = session.act_on_inspector_node(&stamp, InspectorNodeAction::AttachScript("Game.Turret"));
    assert!(result.is_success(), "{}", result.message);
    assert_eq!(turret_field(&session, "Count"), Some(5));
    assert_eq!(session.component_editor_sections()[0].component_type, KEY);
    let result = session.edit_inspector_field(&turret_row_stamp(&session, "Count"), InspectorFieldEdit::Value("3"));
    assert!(result.is_success(), "{}", result.message);
    assert_eq!(turret_field(&session, "Doubled"), Some(6));
    assert_eq!(session.component_editor_frame_bounds("a").unwrap().center().y, 1.5);
    assert_eq!(
        *calls.lock().unwrap(),
        ["added 1", "validate Count 3", "changed Count 3", "frame 3"]
    );
}

#[derive(Debug)]
struct MemberEditor {
    key: &'static str,
    calls: Arc<Mutex<Vec<String>>>,
}

impl ComponentEditorHooks for MemberEditor {
    fn run(
        &mut self,
        hook: ComponentEditorHook<'_>,
        target: &ComponentEditorTarget<'_>,
    ) -> Result<ComponentEditorOutcome, ComponentEditorHookError> {
        assert_eq!(target.component_type, self.key);
        let gain = target.values["settings"]["gain"].as_float().unwrap();
        let mut outcome = ComponentEditorOutcome::default();
        let call = match hook {
            ComponentEditorHook::Validate { changed } => {
                if gain < 0.0 {
                    outcome.refusal = Some(ComponentEditorRefusal {
                        message: "Gain must not be negative.".to_string(),
                        fixed: false,
                    });
                } else if gain > 10.0 {
                    outcome.edits.push(ComponentFieldEdit {
                        path: "settings.gain".to_string(),
                        value: crate::session::ComponentFieldEditValue::Text("10".to_string()),
                    });
                    outcome.refusal = Some(ComponentEditorRefusal {
                        message: "Gain is at most 10.".to_string(),
                        fixed: true,
                    });
                }
                format!("validate {changed} {gain}")
            }
            ComponentEditorHook::Changed { changed } => {
                outcome.edits.push(ComponentFieldEdit {
                    path: "loops".to_string(),
                    value: crate::session::ComponentFieldEditValue::Text(((gain * 2.0) as i64).to_string()),
                });
                format!("changed {changed} {gain}")
            }
            _ => panic!("unexpected member hook: {hook:?}"),
        };
        self.calls.lock().unwrap().push(call);
        Ok(outcome)
    }
}

fn check_member_callbacks(script: &str, key: &'static str) {
    let (mut state, root, member) = crate::state::tests::instance_script_fields::instance_state_for_script(script, key);
    state.set_node_script_field(&root, script, "speed", "9").unwrap();
    state.select_node(&member);
    let mut session = EditorSession::from_state(state);
    let before = session.to_node_file().unwrap();
    let history = session.undo_history_head();
    let calls = Arc::new(Mutex::new(Vec::new()));
    session.replace_component_editors(
        [(key.to_string(), false)],
        Some(Box::new(MemberEditor {
            key,
            calls: calls.clone(),
        })),
    );
    let edit = |session: &mut EditorSession, value: &str| {
        let snapshot = session.snapshot();
        let panel = InspectorPanel::from_snapshot(&snapshot, &AssetStructurePanel::from_snapshot(&snapshot));
        let row = panel
            .rows
            .iter()
            .find(|row| row.script && row.component == script && row.field_key == "settings.gain")
            .unwrap();
        session.edit_inspector_field(&row.stamp, InspectorFieldEdit::Value(value))
    };
    let values = |session: &EditorSession| {
        let snapshot = session.snapshot();
        let node = snapshot.nodes.iter().find(|node| node.id == member).unwrap();
        (
            node.scripts[script]["settings"]["gain"].as_float(),
            node.scripts[script]["loops"].as_integer(),
        )
    };
    let before_values = values(&session);
    let check_override = |session: &EditorSession, gain: f64, loops: i64| {
        let saved = session.to_node_file().unwrap();
        assert_eq!(saved.nodes.len(), 1);
        assert!(saved.nodes[0].scripts.is_empty());
        let overrides = saved.nodes[0].overrides.as_ref().unwrap();
        assert_eq!(overrides["scripts"][script]["speed"].as_float(), Some(9.0));
        let table = &overrides["nodes"][Uuid::from_u128(0x702).to_string().as_str()]["scripts"][script];
        assert_eq!(table["settings"]["gain"].as_float(), Some(gain));
        assert_eq!(table["loops"].as_integer(), Some(loops));
        assert_eq!(values(session), (Some(gain), Some(loops)));
    };

    let result = edit(&mut session, "3");
    assert!(result.is_success(), "{}", result.message);
    assert_eq!(
        *calls.lock().unwrap(),
        ["validate settings.gain 3", "changed settings.gain 3"]
    );
    check_override(&session, 3.0, 6);
    assert!(session.undo().is_success());
    assert_eq!(session.to_node_file().unwrap(), before);
    assert_eq!(values(&session), before_values);
    assert_eq!(session.undo_history_head().0, history.0);
    assert!(session.redo().is_success());
    check_override(&session, 3.0, 6);
    assert!(session.undo().is_success());

    let result = edit(&mut session, "50");
    assert!(result.is_success(), "{}", result.message);
    check_override(&session, 10.0, 20);
    assert_eq!(
        calls.lock().unwrap()[2..],
        ["validate settings.gain 50", "changed settings.gain 10"]
    );
    assert!(
        session
            .snapshot()
            .console_entries
            .iter()
            .any(|entry| entry.message == "Gain is at most 10.")
    );
    assert!(session.undo().is_success());
    assert_eq!(session.to_node_file().unwrap(), before);
    assert_eq!(values(&session), before_values);
    assert_eq!(session.undo_history_head().0, history.0);

    let result = edit(&mut session, "-1");
    assert_eq!(result.error_kind, Some(EditorCommandErrorKind::Validation));
    assert_eq!(calls.lock().unwrap()[4..], ["validate settings.gain -1"]);
    assert!(
        session
            .snapshot()
            .console_entries
            .iter()
            .any(|entry| entry.message == "Gain must not be negative.")
    );
    assert_eq!(session.to_node_file().unwrap(), before);
    assert_eq!(values(&session), before_values);
    assert_eq!(session.undo_history_head().0, history.0);
}

#[test]
fn managed_instance_member_inspector_callbacks_share_the_edit_undo_step() {
    check_member_callbacks("Game.Mover", "script://GameAssembly/Game.Mover");
}

#[test]
fn rust_instance_member_inspector_callbacks_share_the_edit_undo_step() {
    check_member_callbacks("game::Mover", "script://Rust/game::Mover");
}
