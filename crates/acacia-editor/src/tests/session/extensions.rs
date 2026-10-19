use super::*;
use crate::presentation::asset_structure::AssetStructurePanel;
use crate::presentation::inspector::InspectorPanel;

const TURRET: &str = "script://GameAssembly/Game.Turret";

/// A `ComponentEditor<Turret>` that seeds `Count` on attach, refuses a
/// negative count, clamps one above ten through a fix, and keeps `Doubled`
/// at twice the count.
#[derive(Debug, Default)]
struct TurretEditor {
    calls: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
}

impl ComponentEditorHooks for TurretEditor {
    fn run(
        &mut self,
        hook: ComponentEditorHook<'_>,
        target: &ComponentEditorTarget<'_>,
    ) -> Result<ComponentEditorOutcome, String> {
        assert_eq!(target.component_type, TURRET);
        let count = target
            .values
            .get("Count")
            .and_then(acacia_binary::Value::as_integer)
            .unwrap();
        let edit = |path: &str, value: i64| ComponentFieldEdit {
            path: path.to_string(),
            value: value.to_string(),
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
        };
        self.calls.lock().unwrap().push(call);
        Ok(outcome)
    }
}

fn turret_session(
    attached: bool,
) -> (EditorSession, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    let field = |name: &str, default: i64| {
        let mut field = acacia_api_desc::FieldDescriptor::new(name, FieldType::I32);
        field.display_name = name.to_string();
        field.default_value = Some(acacia_api_desc::DescriptorValue(default.into()));
        field
    };
    let mut turret = crate::state::ScriptBehaviorEntry::managed(
        "Game.Turret",
        "Turret",
        1,
        0,
        crate::state::ScriptDimension::General,
    )
    .unwrap();
    turret.descriptor.fields = vec![field("Count", 1), field("Doubled", 2)];
    let mut state = EditorState::default();
    state.set_project("Turret", "/tmp/component-editor", "Loaded");
    state.set_script_behavior_manifest(vec![turret], None);
    let mut node = Node::new("a", "A");
    if attached {
        let table = [("Count", 1), ("Doubled", 2)]
            .into_iter()
            .map(|(name, value)| (name.to_string(), acacia_binary::Value::Integer(value)))
            .collect();
        node.scripts.insert(
            "Game.Turret".to_string(),
            acacia_binary::Value::Table(table),
        );
    }
    state.set_nodes(vec![node]);
    state.select_node("a");
    let mut session = EditorSession::from_state(state);
    let editor = TurretEditor::default();
    let calls = editor.calls.clone();
    session.replace_component_editors([TURRET.to_string()], Some(Box::new(editor)));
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
    let stamp =
        InspectorPanel::from_snapshot(&snapshot, &AssetStructurePanel::from_snapshot(&snapshot))
            .target
            .stamp;

    let result =
        session.act_on_inspector_node(&stamp, InspectorNodeAction::AttachScript("Game.Turret"));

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

#[test]
fn validate_refuses_a_commit_and_on_changed_follows_an_accepted_one() {
    let (mut session, calls) = turret_session(true);

    let refused = session.edit_inspector_field(
        &turret_row_stamp(&session, "Count"),
        InspectorFieldEdit::Value("-1"),
    );
    assert!(!refused.is_success());
    assert_eq!(refused.error_kind, Some(EditorCommandErrorKind::Validation));
    assert_eq!(turret_field(&session, "Count"), Some(1));
    assert!(
        only_the_selection_is_undoable(&session),
        "a refused commit leaves no undo step"
    );
    assert!(session
        .snapshot()
        .console_entries
        .iter()
        .any(|entry| entry.message.contains("Count must not be negative.")));
    assert_eq!(*calls.lock().unwrap(), ["validate Count -1"]);

    let accepted = session.edit_inspector_field(
        &turret_row_stamp(&session, "Count"),
        InspectorFieldEdit::Value("3"),
    );
    assert!(accepted.is_success(), "{}", accepted.message);
    assert_eq!(turret_field(&session, "Count"), Some(3));
    assert_eq!(turret_field(&session, "Doubled"), Some(6));
    assert_eq!(
        calls.lock().unwrap()[1..],
        ["validate Count 3", "changed Count 3"]
    );
    session.undo();
    assert_eq!(turret_field(&session, "Count"), Some(1));
    assert_eq!(turret_field(&session, "Doubled"), Some(2));
    assert!(
        only_the_selection_is_undoable(&session),
        "the commit and OnChanged are one undo step"
    );

    let fixed = session.edit_inspector_field(
        &turret_row_stamp(&session, "Count"),
        InspectorFieldEdit::Value("50"),
    );
    assert!(fixed.is_success(), "{}", fixed.message);
    assert_eq!(turret_field(&session, "Count"), Some(10));
    assert_eq!(turret_field(&session, "Doubled"), Some(20));
    assert_eq!(
        calls.lock().unwrap()[3..],
        ["validate Count 50", "changed Count 10"]
    );
}
