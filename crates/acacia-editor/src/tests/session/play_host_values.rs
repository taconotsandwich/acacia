use acacia_api_desc::FieldType;
use acacia_binary::{Table, Value};
use acacia_editor_protocol::{EditorHostRequest, EditorHostResponse, EditorHostValue};

use crate::host::{EditorHost, object};

use super::super::play_node_actions::lamp_and_fan_state;
use super::*;

fn playing_arrays() -> (EditorSession, SharedGame) {
    let mut state = lamp_and_fan_state();
    let mut manifest = state.component_manifest().unwrap().clone();
    manifest
        .components
        .iter_mut()
        .find(|component| component.name == "Fan")
        .unwrap()
        .fields
        .push(acacia_api_desc::field_descriptor!(
            "samples",
            "Samples",
            FieldType::Array {
                element: Box::new(FieldType::F32)
            }
        ));
    state.set_component_manifest(manifest);
    let mut nodes = state
        .snapshot()
        .nodes
        .iter()
        .map(|node| (**node).clone())
        .collect::<Vec<_>>();
    nodes[0].components.insert(
        "Fan".to_string(),
        Value::Table(Table::from([
            ("speed".to_string(), Value::Float(1.0)),
            (
                "samples".to_string(),
                Value::Array(vec![Value::Float(2.0), Value::Float(4.0)]),
            ),
        ])),
    );
    state.set_nodes(nodes);
    playing_with(EditorSession::from_state(state))
}

fn number(value: f64) -> EditorHostValue {
    object([
        ("kind", "Value".into()),
        ("value", object([("float", EditorHostValue::F64(value))])),
    ])
}

fn request(api: &str, node: Uuid, path: &str) -> EditorHostRequest {
    EditorHostRequest::new(format!("Acacia.Editor.Session.Inspector.{api}"))
        .with_argument("node", node.to_string().into())
        .with_argument("componentType", "Fan".into())
        .with_argument("path", path.into())
}

fn set(session: &mut EditorSession, node: Uuid, path: &str, value: EditorHostValue) -> EditorHostResponse {
    EditorHost::new().dispatch(session, request("SetValue", node, path).with_argument("value", value))
}

#[test]
fn host_set_value_edits_uninspected_runtime_nodes_without_authoring_changes() {
    for paused in [false, true] {
        for (path, value, field, expected) in [
            ("speed", number(9.0), "speed", Value::Float(9.0)),
            (
                "samples[1]",
                number(8.0),
                "samples",
                Value::Array(vec![Value::Float(2.0), Value::Float(8.0)]),
            ),
            (
                "samples",
                object([
                    ("kind", "Array".into()),
                    ("items", EditorHostValue::List(vec![number(5.0), number(9.0)])),
                ]),
                "samples",
                Value::Array(vec![Value::Float(5.0), Value::Float(9.0)]),
            ),
        ] {
            let (mut session, game) = playing_arrays();
            session.set_play_world_view(hierarchy_view());
            let bullet = spawn(&game, "Bullet");
            session.step_play_mode(1).unwrap();
            if paused {
                session.pause_play_mode().unwrap();
            }
            let authored = session.snapshot().nodes;
            let history = session.undo_history_head();
            let response = set(&mut session, bullet, path, value);
            assert!(response.is_success(), "{path}: {response:?}");
            let node = game_node(&game, bullet);
            assert_eq!(node.components["Fan"].as_table().unwrap()[field], expected);
            assert!(node.components.contains_key("Light"));
            assert_eq!(
                sent(&game),
                [(bullet, LiveNodeEdit::ComponentFields("Fan".to_string()))]
            );
            assert_eq!(session.snapshot().nodes, authored);
            assert_eq!(session.undo_history_head(), history);
            session.exit_play_mode().unwrap();
        }
    }
}

#[test]
fn host_array_edit_reaches_runtime_nodes_and_preserves_their_other_fields() {
    let (mut session, game) = playing_arrays();
    session.set_play_world_view(hierarchy_view());
    let bullet = spawn(&game, "Bullet");
    session.step_play_mode(1).unwrap();
    let authored = session.snapshot().nodes;
    let history = session.undo_history_head();
    for (op, arguments, expected) in [
        ("insert", vec![], vec![2.0, 4.0, 0.0]),
        (
            "move",
            vec![("from", EditorHostValue::U64(2)), ("to", EditorHostValue::U64(0))],
            vec![0.0, 2.0, 4.0],
        ),
        ("remove", vec![("index", EditorHostValue::U64(1))], vec![0.0, 4.0]),
    ] {
        let request = arguments.into_iter().fold(
            request("ArrayEdit", bullet, "samples").with_argument("op", op.into()),
            |request, (name, value)| request.with_argument(name, value),
        );
        let response = EditorHost::new().dispatch(&mut session, request);
        assert!(response.is_success(), "{op}: {response:?}");
        let node = game_node(&game, bullet);
        let fan = node.components["Fan"].as_table().unwrap();
        assert_eq!(
            fan["samples"],
            Value::Array(expected.into_iter().map(Value::Float).collect())
        );
        assert_eq!(fan["speed"], Value::Float(1.0));
    }
    assert_eq!(sent(&game).len(), 3);
    assert_eq!(session.snapshot().nodes, authored);
    assert_eq!(session.undo_history_head(), history);
    session.exit_play_mode().unwrap();
}

#[test]
fn host_runtime_value_edits_report_the_games_refusal() {
    let (mut session, game) = playing_arrays();
    let bullet = inspect_spawned(&mut session, &game, "Bullet");
    let before = game_node(&game, bullet);
    game.lock().unwrap().refuses = true;
    assert!(!set(&mut session, bullet, "speed", number(9.0)).is_success());
    let request = request("ArrayEdit", bullet, "samples").with_argument("op", "insert".into());
    assert!(!EditorHost::new().dispatch(&mut session, request).is_success());
    assert_eq!(game_node(&game, bullet), before);
    assert!(sent(&game).is_empty());
    session.exit_play_mode().unwrap();
}

#[test]
fn host_value_edits_load_runtime_nodes_without_any_panel() {
    let (mut session, game) = playing_arrays();
    let bullet = spawn(&game, "Bullet");
    let authored = session.snapshot().nodes;
    let history = session.undo_history_head();
    let response = set(&mut session, bullet, "speed", number(9.0));
    assert!(response.is_success(), "{response:?}");
    let request = request("ArrayEdit", bullet, "samples").with_argument("op", "insert".into());
    let response = EditorHost::new().dispatch(&mut session, request);
    assert!(response.is_success(), "{response:?}");
    let node = game_node(&game, bullet);
    let fan = node.components["Fan"].as_table().unwrap();
    assert_eq!(fan["speed"], Value::Float(9.0));
    assert_eq!(fan["samples"].as_array().unwrap().len(), 3);
    let asked = game.lock().unwrap().asked;
    session.step_play_mode(1).unwrap();
    assert_eq!(
        game.lock().unwrap().asked,
        asked,
        "the edit does not activate a hidden panel view"
    );
    assert_eq!(session.snapshot().nodes, authored);
    assert_eq!(session.undo_history_head(), history);
    session.exit_play_mode().unwrap();
}

const TURRET: &str = "script://GameAssembly/Game.Turret";

/// A turret script's component editor: it refuses a negative `Count` and
/// keeps `Doubled` at twice it.
#[derive(Debug)]
struct TurretEditor;

impl crate::session::ComponentEditorHooks for TurretEditor {
    fn run(
        &mut self,
        hook: crate::session::ComponentEditorHook<'_>,
        target: &crate::session::ComponentEditorTarget<'_>,
    ) -> Result<crate::session::ComponentEditorOutcome, crate::session::ComponentEditorHookError> {
        use crate::session::{ComponentEditorHook, ComponentEditorRefusal, ComponentFieldEdit};
        let count = target
            .values
            .get("Count")
            .and_then(Value::as_integer)
            .unwrap_or_default();
        let mut outcome = crate::session::ComponentEditorOutcome::default();
        match hook {
            ComponentEditorHook::Validate { .. } if count < 0 => {
                outcome.refusal = Some(ComponentEditorRefusal {
                    message: "Count must not be negative.".to_string(),
                    fixed: false,
                });
            }
            ComponentEditorHook::Changed { .. } => outcome.edits.push(ComponentFieldEdit {
                path: "Doubled".to_string(),
                value: crate::session::ComponentFieldEditValue::Text((count * 2).to_string()),
            }),
            _ => {}
        }
        Ok(outcome)
    }
}

/// The lamp world in Play, its lamp carrying a turret script whose
/// component editor is installed.
fn playing_turrets() -> (EditorSession, SharedGame) {
    let mut state = super::super::play::lamp_state();
    let field = |name: &str| acacia_api_desc::FieldDescriptor::new(name, FieldType::I32).with_display_name(name);
    let mut turret =
        crate::state::ScriptBehaviorEntry::managed("Game.Turret", "Turret", 1, 0, crate::state::NodeDimension::General)
            .unwrap();
    turret.descriptor.fields = vec![field("Count"), field("Doubled")];
    state.set_script_behavior_manifest(vec![turret], None);
    let mut nodes = state
        .snapshot()
        .nodes
        .iter()
        .map(|node| (**node).clone())
        .collect::<Vec<_>>();
    nodes[0].scripts.insert(
        "Game.Turret".to_string(),
        Value::Table(Table::from([
            ("Count".to_string(), Value::Integer(1)),
            ("Doubled".to_string(), Value::Integer(2)),
        ])),
    );
    state.set_nodes(nodes);
    let mut session = EditorSession::from_state(state);
    session.replace_component_editors([(TURRET.to_string(), false)], Some(Box::new(TurretEditor)));
    playing_with(session)
}

fn set_turret_count(session: &mut EditorSession, node: Uuid, count: i64) -> EditorHostResponse {
    let request = EditorHostRequest::new("Acacia.Editor.Session.Inspector.SetValue")
        .with_argument("node", node.to_string().into())
        .with_argument("componentType", TURRET.into())
        .with_argument("path", "Count".into())
        .with_argument(
            "value",
            object([
                ("kind", "Value".into()),
                ("value", object([("int", EditorHostValue::I64(count))])),
            ]),
        );
    EditorHost::new().dispatch(session, request)
}

/// The (Count, Doubled) the game holds on `node`'s turret.
fn running_turret(game: &SharedGame, node: Uuid) -> (Value, Value) {
    let node = game_node(game, node);
    let turret = node.scripts["Game.Turret"].as_table().unwrap();
    (turret["Count"].clone(), turret["Doubled"].clone())
}

/// A script field edit on a node only the running game holds goes through
/// the script's component editor as an authored one does: `Validate` can
/// refuse it and `OnChanged` follows it up, in the game alone.
#[test]
fn host_set_value_on_a_runtime_nodes_script_runs_its_component_editor() {
    let (mut session, game) = playing_turrets();
    session.set_play_world_view(hierarchy_view());
    let bullet = spawn(&game, "Bullet");
    session.step_play_mode(1).unwrap();
    let authored = session.snapshot().nodes;
    let history = session.undo_history_head();

    let set = set_turret_count(&mut session, bullet, 4);
    assert!(set.is_success(), "{set:?}");
    assert_eq!(running_turret(&game, bullet), (Value::Integer(4), Value::Integer(8)));
    assert_eq!(sent(&game), [(bullet, LiveNodeEdit::Scripts)]);

    let refused = set_turret_count(&mut session, bullet, -3);
    assert!(!refused.is_success(), "Validate refuses a negative count: {refused:?}");
    assert_eq!(running_turret(&game, bullet), (Value::Integer(4), Value::Integer(8)));
    assert!(sent(&game).is_empty(), "a refused edit reaches no game");

    assert_eq!(session.snapshot().nodes, authored);
    assert_eq!(session.undo_history_head(), history);
    session.exit_play_mode().unwrap();
}

#[derive(Debug)]
struct FanEditor;

impl crate::session::ComponentEditorHooks for FanEditor {
    fn run(
        &mut self,
        hook: crate::session::ComponentEditorHook<'_>,
        target: &crate::session::ComponentEditorTarget<'_>,
    ) -> Result<crate::session::ComponentEditorOutcome, crate::session::ComponentEditorHookError> {
        use crate::session::{
            ComponentEditorHook, ComponentEditorRefusal, ComponentFieldEdit, ComponentFieldEditValue,
        };
        let speed = target.values.get("speed").and_then(Value::as_float).unwrap_or_default();
        let mut outcome = crate::session::ComponentEditorOutcome::default();
        match hook {
            ComponentEditorHook::Validate { .. } if speed < 0.0 => {
                outcome.refusal = Some(ComponentEditorRefusal {
                    message: "Speed must not be negative.".to_string(),
                    fixed: false,
                });
            }
            ComponentEditorHook::Changed { .. } => {
                outcome.edits.push(ComponentFieldEdit {
                    path: "samples".to_string(),
                    value: ComponentFieldEditValue::Json(serde_json::json!([speed, speed * 2.0])),
                });
            }
            _ => {}
        }
        Ok(outcome)
    }
}

#[test]
fn host_set_value_on_a_runtime_nodes_engine_component_runs_its_component_editor() {
    let (mut session, game) = playing_arrays();
    session.replace_component_editors([("acacia.test.Fan".to_string(), false)], Some(Box::new(FanEditor)));
    session.set_play_world_view(hierarchy_view());
    let bullet = spawn(&game, "Bullet");
    session.step_play_mode(1).unwrap();
    let authored = session.snapshot().nodes;
    let history = session.undo_history_head();

    let accepted = set(&mut session, bullet, "speed", number(4.0));
    assert!(accepted.is_success(), "{accepted:?}");
    let fan = game_node(&game, bullet).components["Fan"].as_table().unwrap().clone();
    assert_eq!(fan["speed"], Value::Float(4.0));
    assert_eq!(fan["samples"], Value::Array(vec![Value::Float(4.0), Value::Float(8.0)]));
    assert_eq!(
        sent(&game),
        [(bullet, LiveNodeEdit::ComponentFields("Fan".to_string()))]
    );

    let refused = set(&mut session, bullet, "speed", number(-2.0));
    assert!(!refused.is_success(), "Validate refuses a negative speed: {refused:?}");
    let fan = game_node(&game, bullet).components["Fan"].as_table().unwrap().clone();
    assert_eq!(fan["speed"], Value::Float(4.0));
    assert!(sent(&game).is_empty(), "a refused edit reaches no game");

    assert_eq!(session.snapshot().nodes, authored);
    assert_eq!(session.undo_history_head(), history);
    session.exit_play_mode().unwrap();
}
