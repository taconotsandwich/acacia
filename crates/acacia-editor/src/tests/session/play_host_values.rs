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
    let mut nodes = state.snapshot().nodes;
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
        ("kind", "Double".into()),
        ("doubleValue", EditorHostValue::F64(value)),
    ])
}

fn request(api: &str, node: Uuid, path: &str) -> EditorHostRequest {
    EditorHostRequest::new(format!("Acacia.Editor.Inspection.Inspector.{api}"))
        .with_argument("node", node.to_string().into())
        .with_argument("componentType", "Fan".into())
        .with_argument("path", path.into())
}

fn set(
    session: &mut EditorSession,
    node: Uuid,
    path: &str,
    value: EditorHostValue,
) -> EditorHostResponse {
    EditorHost::new().dispatch(
        session,
        request("SetValue", node, path).with_argument("value", value),
    )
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
                    (
                        "items",
                        EditorHostValue::List(vec![number(5.0), number(9.0)]),
                    ),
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
            vec![
                ("from", EditorHostValue::U64(2)),
                ("to", EditorHostValue::U64(0)),
            ],
            vec![0.0, 2.0, 4.0],
        ),
        (
            "remove",
            vec![("index", EditorHostValue::U64(1))],
            vec![0.0, 4.0],
        ),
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
    assert!(
        !EditorHost::new()
            .dispatch(&mut session, request)
            .is_success()
    );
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
