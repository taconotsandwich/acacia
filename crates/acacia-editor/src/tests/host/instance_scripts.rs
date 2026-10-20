use super::*;
use acacia_binary::Value;

const SCRIPT: &str = "Game.Mover";

fn fixture() -> (EditorFixture, String, String) {
    let (state, root, member) = crate::state::tests::instance_script_fields::instance_state();
    (
        EditorFixture::with_session(EditorSession::from_state(state)),
        root,
        member,
    )
}

fn request(api: &str, id: &str, path: &str) -> EditorHostRequest {
    EditorHostRequest::new(format!("Acacia.Editor.Inspection.Inspector.{api}"))
        .with_argument("node", id.to_string().into())
        .with_argument(
            "componentType",
            object([
                ("stableId", "script://GameAssembly/Game.Mover".into()),
                ("displayName", "Mover".into()),
            ]),
        )
        .with_argument("path", path.into())
}

fn number(value: f64) -> EditorHostValue {
    object([
        ("kind", "Double".into()),
        ("doubleValue", EditorHostValue::F64(value)),
    ])
}

fn stored(host: &EditorFixture, id: &str, field: &str) -> Value {
    host.session
        .snapshot()
        .nodes
        .iter()
        .find(|node| node.id == id)
        .unwrap()
        .scripts[SCRIPT][field]
        .clone()
}

#[test]
fn host_set_value_edits_inherited_script_scalars_and_nested_fields() {
    let (_, root, member) = fixture();
    for id in [member, root] {
        for (path, value, field, expected) in [
            ("speed", number(9.0), "speed", Value::Float(9.0)),
            (
                "mode",
                object([("kind", "Enum".into()), ("textValue", "Run".into())]),
                "mode",
                Value::String("Run".to_string()),
            ),
            (
                "mask",
                object([
                    ("kind", "Int64".into()),
                    ("int64Value", EditorHostValue::I64(5)),
                ]),
                "mask",
                Value::Integer(5),
            ),
            (
                "target",
                object([("kind", "String".into()), ("textValue", "enemy".into())]),
                "target",
                Value::String("enemy".to_string()),
            ),
            (
                "settings.gain",
                number(7.0),
                "settings",
                Value::Table(acacia_binary::Table::from_iter([
                    ("gain".to_string(), Value::Float(7.0)),
                    ("enabled".to_string(), Value::Boolean(true)),
                ])),
            ),
        ] {
            let (mut host, _, _) = fixture();
            let before = stored(&host, &id, field);
            let result =
                host.dispatch(request("SetValue", &id, path).with_argument("value", value));
            assert!(result.is_success(), "{path}: {result:?}");
            assert_eq!(stored(&host, &id, field), expected);
            assert!(host.session.undo().is_success());
            assert_eq!(stored(&host, &id, field), before);
            assert!(host.session.redo().is_success());
            assert_eq!(stored(&host, &id, field), expected);
        }
    }
}

#[test]
fn host_set_value_edits_a_script_array_and_rejects_invalid_values_atomically() {
    let (mut host, root, member) = fixture();
    host.session.select_node(&root);
    let array = |items| {
        object([
            ("kind", "Array".into()),
            ("items", EditorHostValue::List(items)),
        ])
    };
    let result = host.dispatch(
        request("SetValue", &member, "scores")
            .with_argument("value", array(vec![number(4.0), number(8.0)])),
    );
    assert!(result.is_success(), "{result:?}");
    assert_eq!(host.session.snapshot().selected_node_id, root);
    let expected = Value::Array(vec![Value::Integer(4), Value::Integer(8)]);
    assert_eq!(stored(&host, &member, "scores"), expected);
    let history = host.session.undo_history_head();
    let invalid = host.dispatch(request("SetValue", &member, "scores").with_argument(
        "value",
        array(vec![object([
            ("kind", "String".into()),
            ("textValue", "invalid".into()),
        ])]),
    ));
    assert!(!invalid.is_success());
    assert_eq!(stored(&host, &member, "scores"), expected);
    assert_eq!(host.session.undo_history_head(), history);
    assert!(host.session.undo().is_success());
    assert_eq!(
        stored(&host, &member, "scores"),
        Value::Array(vec![
            Value::Integer(1),
            Value::Integer(2),
            Value::Integer(3)
        ])
    );
}

#[test]
fn host_set_value_edits_member_script_references_and_numeric_leaves_beside_them() {
    let (state, _, member, friendly) =
        crate::state::tests::instance_script_references::reference_instance_state();
    let mut host = EditorFixture::with_session(EditorSession::from_state(state));
    let reference_request = |path| {
        request("SetValue", &member, path).with_argument(
            "componentType",
            "script://GameAssembly/Game.OwnerScript".into(),
        )
    };
    let result = host.dispatch(reference_request("holder.target").with_argument(
        "value",
        object([
            ("kind", "ReferenceType".into()),
            ("typeId", EditorHostValue::U64(friendly)),
        ]),
    ));
    assert!(result.is_success(), "{result:?}");
    let result = host.dispatch(
        reference_request("aggregate_targets[0].Weight").with_argument("value", number(12.0)),
    );
    assert!(result.is_success(), "{result:?}");
    let snapshot = host.session.snapshot();
    let node = snapshot
        .nodes
        .iter()
        .find(|node| node.id == member)
        .unwrap();
    let script = &node.scripts["Game.OwnerScript"];
    let rid = script["holder"]["target"].as_integer().unwrap() as u64;
    assert_eq!(node.refs.get(rid).unwrap().type_id(), friendly);
    assert_eq!(
        script["aggregate_targets"][0]["Weight"].as_integer(),
        Some(12)
    );
}
