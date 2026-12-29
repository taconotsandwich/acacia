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
    EditorHostRequest::new(format!("Acacia.Editor.Session.Inspector.{api}"))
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
        ("kind", "Value".into()),
        ("value", object([("float", EditorHostValue::F64(value))])),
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
                object([("kind", "Enum".into()), ("stringValue", "Run".into())]),
                "mode",
                Value::String("Run".to_string()),
            ),
            (
                "mask",
                object([
                    ("kind", "Value".into()),
                    ("value", object([("int", EditorHostValue::I64(5))])),
                ]),
                "mask",
                Value::Integer(5),
            ),
            (
                "target",
                object([
                    ("kind", "Value".into()),
                    ("value", object([("string", "enemy".into())])),
                ]),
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
            let result = host.dispatch(request("SetValue", &id, path).with_argument("value", value));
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
    let array = |items| object([("kind", "Array".into()), ("items", EditorHostValue::List(items))]);
    let result = host
        .dispatch(request("SetValue", &member, "scores").with_argument("value", array(vec![number(4.0), number(8.0)])));
    assert!(result.is_success(), "{result:?}");
    assert_eq!(host.session.snapshot().selected_node_id, root);
    let expected = Value::Array(vec![Value::Integer(4), Value::Integer(8)]);
    assert_eq!(stored(&host, &member, "scores"), expected);
    let history = host.session.undo_history_head();
    let invalid = host.dispatch(request("SetValue", &member, "scores").with_argument(
        "value",
        array(vec![object([
            ("kind", "Value".into()),
            ("value", object([("string", "invalid".into())])),
        ])]),
    ));
    assert!(!invalid.is_success());
    assert_eq!(stored(&host, &member, "scores"), expected);
    assert_eq!(host.session.undo_history_head(), history);
    assert!(host.session.undo().is_success());
    assert_eq!(
        stored(&host, &member, "scores"),
        Value::Array(vec![Value::Integer(1), Value::Integer(2), Value::Integer(3)])
    );
}

#[test]
fn host_set_value_edits_member_script_references_and_numeric_leaves_beside_them() {
    let (state, _, member, friendly) = crate::state::tests::instance_script_references::reference_instance_state();
    let mut host = EditorFixture::with_session(EditorSession::from_state(state));
    let reference_request = |path| {
        request("SetValue", &member, path)
            .with_argument("componentType", "script://GameAssembly/Game.OwnerScript".into())
    };
    let result = host.dispatch(reference_request("holder.target").with_argument(
        "value",
        object([
            ("kind", "Reference".into()),
            ("concreteTypeId", EditorHostValue::U64(friendly)),
        ]),
    ));
    assert!(result.is_success(), "{result:?}");
    let result = host.dispatch(reference_request("aggregate_targets[0].Weight").with_argument("value", number(12.0)));
    assert!(result.is_success(), "{result:?}");
    let snapshot = host.session.snapshot();
    let node = snapshot.nodes.iter().find(|node| node.id == member).unwrap();
    let script = &node.scripts["Game.OwnerScript"];
    let rid = script["holder"]["target"].as_integer().unwrap() as u64;
    assert_eq!(node.refs.get(rid).unwrap().type_id(), friendly);
    assert_eq!(script["aggregate_targets"][0]["Weight"].as_integer(), Some(12));
}

#[test]
fn host_array_edit_mutates_inherited_script_arrays_without_changing_selection() {
    let (_, root, member) = fixture();
    for id in [member, root] {
        let (mut host, selected, _) = fixture();
        host.session.select_node(&selected);
        let edit = |op| request("ArrayEdit", &id, "scores").with_argument("op", op);
        let result = host.dispatch(edit("insert".into()));
        assert!(result.is_success(), "{result:?}");
        assert_eq!(host.session.snapshot().selected_node_id, selected);
        assert_eq!(stored(&host, &id, "scores").as_array().unwrap().len(), 4);
        assert!(host.session.undo().is_success());
        assert_eq!(stored(&host, &id, "scores").as_array().unwrap().len(), 3);
        assert!(host.session.redo().is_success());
        let result = host.dispatch(
            edit("move".into())
                .with_argument("from", EditorHostValue::U64(3))
                .with_argument("to", EditorHostValue::U64(0)),
        );
        assert!(result.is_success(), "{result:?}");
        assert_eq!(
            stored(&host, &id, "scores"),
            Value::Array(vec![
                Value::Integer(0),
                Value::Integer(1),
                Value::Integer(2),
                Value::Integer(3)
            ])
        );
        let result = host.dispatch(edit("remove".into()).with_argument("index", EditorHostValue::U64(0)));
        assert!(result.is_success(), "{result:?}");
        let source = Value::Array(vec![Value::Integer(1), Value::Integer(2), Value::Integer(3)]);
        assert_eq!(stored(&host, &id, "scores"), source);
        let history = host.session.undo_history_head();
        let invalid = host.dispatch(edit("remove".into()).with_argument("index", EditorHostValue::U64(99)));
        assert!(!invalid.is_success());
        assert_eq!(host.session.undo_history_head(), history);
        assert_eq!(stored(&host, &id, "scores"), source);
    }
}

#[test]
fn host_array_edit_refuses_an_index_that_is_not_a_whole_unsigned_number() {
    let (mut host, root, _) = fixture();
    let edit = |op: &str| request("ArrayEdit", &root, "scores").with_argument("op", op.into());
    let source = stored(&host, &root, "scores");
    let history = host.session.undo_history_head();
    let refusals = [
        ("index", edit("remove").with_argument("index", EditorHostValue::I64(-1))),
        (
            "index",
            edit("remove").with_argument("index", EditorHostValue::F64(1.7)),
        ),
        (
            "index",
            edit("remove").with_argument("index", EditorHostValue::F64(f64::INFINITY)),
        ),
        (
            "from",
            edit("move")
                .with_argument("from", EditorHostValue::I64(-1))
                .with_argument("to", EditorHostValue::U64(0)),
        ),
        (
            "to",
            edit("move")
                .with_argument("from", EditorHostValue::U64(0))
                .with_argument("to", EditorHostValue::F64(1.5)),
        ),
    ];
    for (argument, refused) in refusals {
        let response = host.dispatch(refused);
        let error = response
            .error
            .unwrap_or_else(|| panic!("ArrayEdit took a bad '{argument}'"));
        assert_eq!(error.kind, EditorHostErrorKind::InvalidArguments, "{}", error.message);
        assert!(error.message.contains(&format!("'{argument}'")), "{}", error.message);
    }
    assert_eq!(stored(&host, &root, "scores"), source);
    assert_eq!(host.session.undo_history_head(), history);
}

#[test]
fn host_array_edit_mutates_member_script_reference_collections_and_sweeps_entries() {
    let (state, _, member, friendly) = crate::state::tests::instance_script_references::reference_instance_state();
    let mut host = EditorFixture::with_session(EditorSession::from_state(state));
    let reference_request = |api, path| {
        request(api, &member, path).with_argument("componentType", "script://GameAssembly/Game.OwnerScript".into())
    };
    let result = host.dispatch(reference_request("SetValue", "targets[0]").with_argument(
        "value",
        object([
            ("kind", "Reference".into()),
            ("concreteTypeId", EditorHostValue::U64(friendly)),
        ]),
    ));
    assert!(result.is_success(), "{result:?}");
    let edit = |op| reference_request("ArrayEdit", "targets").with_argument("op", op);
    let result = host.dispatch(edit("insert".into()));
    assert!(result.is_success(), "{result:?}");
    let result = host.dispatch(
        edit("move".into())
            .with_argument("from", EditorHostValue::U64(0))
            .with_argument("to", EditorHostValue::U64(1)),
    );
    assert!(result.is_success(), "{result:?}");
    let result = host.dispatch(edit("remove".into()).with_argument("index", EditorHostValue::U64(1)));
    assert!(result.is_success(), "{result:?}");
    let snapshot = host.session.snapshot();
    let node = snapshot.nodes.iter().find(|node| node.id == member).unwrap();
    assert_eq!(
        node.scripts["Game.OwnerScript"]["targets"],
        Value::Array(vec![Value::Integer(0)])
    );
    assert_eq!(node.refs.len(), 2);
    assert!(snapshot.nodes[0].overrides.is_none());
}

#[test]
fn host_revert_property_removes_a_member_script_field_override() {
    let (mut host, _, member) = fixture();
    assert!(
        host.session
            .set_node_script_field(&member, SCRIPT, "speed", "9")
            .is_success()
    );
    let response = host.dispatch(request("RevertProperty", &member, "speed"));
    assert!(response.is_success(), "{response:?}");
    assert_eq!(stored(&host, &member, "speed").as_float(), Some(3.5));
    assert!(host.session.snapshot().nodes[0].overrides.is_none());
}
