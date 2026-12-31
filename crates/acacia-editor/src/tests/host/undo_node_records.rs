use super::undo_operations::{EXECUTE, RECORD, children_of, general_node, open_project, redo, succeeds, undo};
use super::*;
use crate::host::values::{node_snapshot_from_value, node_snapshot_value};

const CAPTURE: &str = "Acacia.Editor.Session.WorldNodes.Capture";
const DELETE: &str = "Acacia.Editor.Session.WorldNodes.Delete";
const REPARENT: &str = "Acacia.Editor.Session.WorldNodes.Reparent";
const REMOVE_COMPONENT: &str = "Acacia.Editor.Session.Inspector.RemoveComponent";

pub(super) fn capture(host: &mut EditorFixture, node: &str) -> EditorHostValue {
    let response = host.dispatch(EditorHostRequest::new(CAPTURE).with_argument("node", node.into()));
    assert!(response.is_success(), "capture {node}: {response:?}");
    response.value.expect("a snapshot")
}

fn clear_history(host: &mut EditorFixture) {
    succeeds(host, EditorHostRequest::new("Acacia.Editor.Session.Undo.Clear"));
}

/// A request of `api` for `operation`, carrying `snapshot` when given one.
fn request(api: &str, operation: serde_json::Value, snapshot: Option<&EditorHostValue>) -> EditorHostRequest {
    let EditorHostValue::Object(mut fields) = EditorHostValue::from_json(operation) else {
        panic!("an operation is an object");
    };
    if let Some(snapshot) = snapshot {
        fields.insert("previousSnapshot".to_string(), snapshot.clone());
    }
    EditorHostRequest::new(api).with_argument("operation", EditorHostValue::Object(fields))
}

fn record(operation: serde_json::Value, snapshot: Option<&EditorHostValue>) -> EditorHostRequest {
    request(RECORD, operation, snapshot)
}

/// The error a refused request answers with, after checking it left no
/// undo step.
fn refused(host: &mut EditorFixture, request: EditorHostRequest) -> acacia_editor_protocol::EditorHostError {
    let response = host.dispatch(request);
    let error = response.error.expect("refused");
    assert!(!host.session.snapshot().can_undo, "a refused record adds no step");
    error
}

fn nodes(host: &EditorFixture) -> Vec<Node> {
    host.session
        .snapshot()
        .nodes
        .iter()
        .map(|node| (**node).clone())
        .collect()
}

/// A root with the children First, Middle and Last, where Middle holds Left
/// and Right. A child deleted between First and Middle leaves a gap in the
/// children's orders.
struct Family {
    root: String,
    first: String,
    middle: String,
    last: String,
    left: String,
    right: String,
}

fn family(host: &mut EditorFixture) -> Family {
    let root = general_node(host, "Root", None);
    let first = general_node(host, "First", Some(&root));
    let gap = general_node(host, "Gap", Some(&root));
    let middle = general_node(host, "Middle", Some(&root));
    let last = general_node(host, "Last", Some(&root));
    let left = general_node(host, "Left", Some(&middle));
    let right = general_node(host, "Right", Some(&middle));
    succeeds(
        host,
        EditorHostRequest::new(DELETE).with_argument("node", gap.as_str().into()),
    );
    clear_history(host);
    Family {
        root,
        first,
        middle,
        last,
        left,
        right,
    }
}

/// A capture changes nothing and adds no undo step, and a node the world
/// does not hold has none.
#[test]
fn capture_reads_a_node_without_changing_the_world() {
    let (_temp, _project_dir, mut host) = open_project();
    let family = family(&mut host);
    let before = nodes(&host);

    let snapshot = node_snapshot_from_value(&capture(&mut host, &family.middle)).unwrap();
    assert_eq!(snapshot.root().id, family.middle);
    assert_eq!(snapshot.root().parent_id.as_deref(), Some(family.root.as_str()));
    assert_eq!(nodes(&host), before);
    assert!(!host.session.snapshot().can_undo);

    let unknown = uuid::Uuid::new_v4().to_string();
    let response = host.dispatch(EditorHostRequest::new(CAPTURE).with_argument("node", unknown.as_str().into()));
    let error = response.error.expect("refused");
    assert_eq!(error.kind, EditorHostErrorKind::State);
    assert!(error.message.contains(&unknown), "{error:?}");
}

/// What a capture answers with holds every member of every node exactly:
/// reading it back gives the snapshot the world gave.
#[test]
fn a_captured_snapshot_reads_back_exactly() {
    let root = uuid::Uuid::from_u128(0xA01).to_string();
    let scripted = uuid::Uuid::from_u128(0xA02).to_string();
    let flat = uuid::Uuid::from_u128(0xA03).to_string();
    let placed = uuid::Uuid::from_u128(0xA04).to_string();
    let outside = uuid::Uuid::from_u128(0xA05).to_string();

    let mut values = acacia_binary::Table::new();
    values.insert("third".to_string(), acacia_binary::Value::Float(1.0 / 3.0));
    values.insert("tiny".to_string(), acacia_binary::Value::Float(f64::MIN_POSITIVE));
    values.insert("tenth".to_string(), acacia_binary::Value::Float(f64::from(0.1_f32)));
    values.insert("most".to_string(), acacia_binary::Value::Integer(i64::MAX));
    values.insert("least".to_string(), acacia_binary::Value::Integer(i64::MIN));
    values.insert("on".to_string(), acacia_binary::Value::Boolean(true));
    values.insert(
        "text".to_string(),
        acacia_binary::Value::String("tab\t\"quoted\"".to_string()),
    );
    values.insert(
        "when".to_string(),
        acacia_binary::Value::Datetime("2001-02-03T04:05:06Z".to_string()),
    );
    values.insert(
        "list".to_string(),
        acacia_binary::Value::Array(vec![
            acacia_binary::Value::Float(-0.0),
            acacia_binary::Value::Table(acacia_binary::Table::from([(
                "inner".to_string(),
                acacia_binary::Value::Array(Vec::new()),
            )])),
        ]),
    );

    let mut holder = Node::new(root.clone(), "Holder").with_order(7).with_transform(
        [0.1, -1.0e-7, 3.333_333_3],
        [0.5, -0.5, 0.5, 0.5],
        [1.0, 2.5, 1.0e9],
    );
    holder
        .components
        .insert("Sample".to_string(), acacia_binary::Value::Table(values.clone()));
    holder
        .refs
        .insert(
            1,
            acacia_node::SerializedReferenceEntry::new(
                0xa100,
                vec![0; 8],
                std::collections::BTreeMap::from([("Label".to_string(), b"kept".to_vec())]),
            )
            .unwrap(),
        )
        .unwrap();

    let mut script_owner = Node::new_with_dimension(scripted.clone(), "Scripted", NodeDimension::General)
        .with_parent_id(Some(root.clone()))
        .with_order(-3);
    script_owner
        .scripts
        .insert("Game.Mover".to_string(), acacia_binary::Value::Table(values));

    let flat_child = Node::new(flat.clone(), "Flat")
        .with_parent_id(Some(scripted.clone()))
        .with_transform_2d(acacia_node::TransformData2D {
            position: [0.3, -7.25],
            rotation: 0.7,
            scale: [1.5, 0.1],
        });

    let mut overrides = acacia_binary::Table::new();
    overrides.insert(
        "schema".to_string(),
        acacia_binary::Value::Integer(acacia_node::node_instance::OVERRIDE_SCHEMA),
    );
    overrides.insert(
        "components".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::from([(
            "Sample".to_string(),
            acacia_binary::Value::Table(acacia_binary::Table::from([(
                "gain".to_string(),
                acacia_binary::Value::Float(0.3),
            )])),
        )])),
    );
    let mut instance = Node::new(placed.clone(), "Placed")
        .with_parent_id(Some(root.clone()))
        .with_order(2);
    instance.instance = Some("assets/node-assets/enemy.acacia".to_string());
    instance.overrides = Some(overrides);

    let mut state = EditorState::default();
    state.set_nodes(vec![
        Node::new(outside.clone(), "Outside"),
        flat_child,
        holder,
        instance,
        script_owner,
    ]);
    state.set_node_active(&scripted, false).unwrap();
    let mut host = EditorFixture::with_session(EditorSession::from_state(state));

    let captured = host
        .session
        .edit_context()
        .state()
        .capture_node_snapshot(&root)
        .unwrap();
    assert_eq!(captured.indices(), [1, 2, 3, 4]);
    assert_eq!(
        captured.sibling_orders(),
        &std::collections::BTreeMap::from([(outside, 0), (root.clone(), 7)])
    );
    assert_eq!(node_snapshot_value(&captured).unwrap(), capture(&mut host, &root));
    let read_back = node_snapshot_from_value(&capture(&mut host, &root)).unwrap();
    assert_eq!(read_back, captured);
    assert!(!read_back.node_file().unwrap().nodes.is_empty());

    let scripted_snapshot = node_snapshot_from_value(&capture(&mut host, &scripted)).unwrap();
    assert_eq!(scripted_snapshot.root().parent_id.as_deref(), Some(root.as_str()));
    assert!(!scripted_snapshot.root().active);
    assert_eq!(scripted_snapshot.indices(), [1, 4]);
}

/// A value that is no snapshot is refused with what is wrong with it.
#[test]
fn a_value_that_is_no_snapshot_is_refused() {
    let (_temp, _project_dir, mut host) = open_project();
    let family = family(&mut host);
    let EditorHostValue::Object(snapshot) = capture(&mut host, &family.middle) else {
        panic!("a snapshot is an object");
    };
    let without = |member: &str| {
        let mut fields = snapshot.clone();
        fields.remove(member);
        EditorHostValue::Object(fields)
    };
    let with = |member: &str, value: EditorHostValue| {
        let mut fields = snapshot.clone();
        fields.insert(member.to_string(), value);
        EditorHostValue::Object(fields)
    };
    let message = |value: EditorHostValue| node_snapshot_from_value(&value).unwrap_err().to_string();

    assert_eq!(message("snapshot".into()), "it is not an object");
    assert_eq!(message(without("nodes")), "its 'nodes' is missing or malformed");
    assert!(message(with("nodes", "not base64!".into())).starts_with("its 'nodes' is not base64"));
    assert!(message(with("nodes", "AAAA".into())).starts_with("its node file cannot be packed or read"));
    assert_eq!(
        message(with("parent", EditorHostValue::U64(3))),
        "its 'parent' is missing or malformed"
    );
    assert_eq!(message(without("indices")), "its 'indices' is missing or malformed");
    assert_eq!(
        message(with("indices", EditorHostValue::List(vec![EditorHostValue::I64(-1)]))),
        "its 'indices' is missing or malformed"
    );
    assert_eq!(
        message(with("indices", EditorHostValue::List(Vec::new()))),
        "it does not hold one node with its subtree"
    );
    assert_eq!(
        message(without("siblingOrders")),
        "its 'siblingOrders' is missing or malformed"
    );
    assert_eq!(
        message(with("siblingOrders", object([("node", EditorHostValue::F64(0.5))]))),
        "its 'siblingOrders' is missing or malformed"
    );
    assert!(
        node_snapshot_from_value(&without("parent")).is_ok(),
        "a root has no parent"
    );
}

/// Recording a node other code made names that node: undo deletes it and
/// redo brings back the very node.
#[test]
fn record_create_node_undoes_by_deleting_the_node_it_names() {
    let (_temp, _project_dir, mut host) = open_project();
    let root = general_node(&mut host, "Root", None);
    let before = nodes(&host);
    let made = general_node(&mut host, "Made", Some(&root));
    let after = nodes(&host);
    clear_history(&mut host);

    let create = serde_json::json!({
        "kind": "CreateNode", "label": "Add made", "node": made,
        "options": { "name": "Made", "dimension": "general", "parent": root }
    });
    succeeds(&mut host, record(create, None));
    assert_eq!(nodes(&host), after, "record leaves the edit as it is");
    assert_eq!(host.session.snapshot().undo_label, "Add made");
    undo(&mut host);
    assert_eq!(nodes(&host), before);
    redo(&mut host);
    assert_eq!(nodes(&host), after);
}

/// A CreateNode record is refused without its node, for a node the world
/// does not hold, for one that is not what the options made, and for one
/// the world cannot lose.
#[test]
fn record_create_node_refuses_a_node_its_options_did_not_make() {
    let (_temp, _project_dir, mut host) = open_project();
    let root = general_node(&mut host, "Root", None);
    let made = general_node(&mut host, "Made", Some(&root));
    clear_history(&mut host);
    let create = |node: serde_json::Value, name: &str, dimension: &str, parent: serde_json::Value| {
        record(
            serde_json::json!({
                "kind": "CreateNode", "label": "Add made", "node": node,
                "options": { "name": name, "dimension": dimension, "parent": parent }
            }),
            None,
        )
    };

    let error = refused(
        &mut host,
        create(serde_json::Value::Null, "Made", "general", root.clone().into()),
    );
    assert_eq!(error.kind, EditorHostErrorKind::InvalidArguments);
    assert!(error.message.contains("requires 'node'"), "{error:?}");

    let unknown = uuid::Uuid::new_v4().to_string();
    let error = refused(
        &mut host,
        create(unknown.clone().into(), "Made", "general", root.clone().into()),
    );
    assert_eq!(error.kind, EditorHostErrorKind::Validation);
    assert!(error.message.contains("is not in the world"), "{error:?}");

    for (name, dimension, parent, member) in [
        ("Other", "general", serde_json::Value::from(root.clone()), "name"),
        ("Made", "3d", root.clone().into(), "dimension"),
        ("Made", "general", serde_json::Value::Null, "parent"),
    ] {
        let error = refused(&mut host, create(made.clone().into(), name, dimension, parent));
        assert_eq!(error.kind, EditorHostErrorKind::Validation);
        assert!(error.message.contains(&format!("the {member} the")), "{error:?}");
    }

    succeeds(
        &mut host,
        create(made.clone().into(), " Made ", "general", root.clone().into()),
    );
    succeeds(&mut host, create(made.into(), "", "general", root.into()));
}

/// The world's only root is no node a CreateNode record can take back.
#[test]
fn record_create_node_refuses_the_only_root() {
    let node = Node::new_with_dimension(uuid::Uuid::new_v4().to_string(), "Only", NodeDimension::General);
    let id = node.id.clone();
    let mut state = EditorState::default();
    state.set_nodes(vec![node]);
    let mut host = EditorFixture::with_session(EditorSession::from_state(state));
    let create = serde_json::json!({
        "kind": "CreateNode", "label": "Add only", "node": id,
        "options": { "name": "Only", "dimension": "general", "parent": null }
    });
    let error = refused(&mut host, record(create, None));
    assert_eq!(error.kind, EditorHostErrorKind::Validation);
    assert!(error.message.contains("cannot lose node"), "{error:?}");
}

/// Recording a deleted subtree with the capture from before puts every
/// node back as it was, at its place, and redo deletes them again.
#[test]
fn record_delete_node_puts_the_subtree_back_as_it_was() {
    let (_temp, _project_dir, mut host) = open_project();
    let family = family(&mut host);
    let before = nodes(&host);
    let snapshot = capture(&mut host, &family.middle);
    succeeds(
        &mut host,
        EditorHostRequest::new(DELETE).with_argument("node", family.middle.as_str().into()),
    );
    let after = nodes(&host);
    clear_history(&mut host);

    let delete = serde_json::json!({
        "kind": "DeleteNode", "label": "Drop middle", "node": family.middle,
        "options": { "keepChildren": false }
    });
    succeeds(&mut host, record(delete, Some(&snapshot)));
    assert_eq!(nodes(&host), after, "record leaves the edit as it is");
    assert_eq!(host.session.snapshot().undo_label, "Drop middle");
    undo(&mut host);
    assert_eq!(nodes(&host), before);
    assert_eq!(children_of(&host, Some(&family.middle)), [family.left, family.right]);
    redo(&mut host);
    assert_eq!(nodes(&host), after);
}

/// Recording a node deleted alone puts it back between its siblings, with
/// its children under it again and every sibling at its former order.
#[test]
fn record_delete_node_keeping_children_puts_the_node_back_among_them() {
    let (_temp, _project_dir, mut host) = open_project();
    let family = family(&mut host);
    let before = nodes(&host);
    let snapshot = capture(&mut host, &family.middle);
    let keep = || object([("keepChildren", true.into())]);
    succeeds(
        &mut host,
        EditorHostRequest::new(DELETE)
            .with_argument("node", family.middle.as_str().into())
            .with_argument("options", keep()),
    );
    let after = nodes(&host);
    assert_eq!(
        children_of(&host, Some(&family.root)),
        [
            family.first.clone(),
            family.left.clone(),
            family.right.clone(),
            family.last.clone()
        ]
    );
    clear_history(&mut host);

    let delete = serde_json::json!({
        "kind": "DeleteNode", "label": "Flatten", "node": family.middle, "options": { "keepChildren": true }
    });
    succeeds(&mut host, record(delete, Some(&snapshot)));
    undo(&mut host);
    assert_eq!(nodes(&host), before);
    redo(&mut host);
    assert_eq!(nodes(&host), after);
}

/// Recording a node moved among its own siblings puts every sibling back
/// at its former order, gaps included.
#[test]
fn record_reparent_node_within_its_parent_restores_every_sibling_order() {
    let (_temp, _project_dir, mut host) = open_project();
    let family = family(&mut host);
    let before = nodes(&host);
    let snapshot = capture(&mut host, &family.last);
    let options = || {
        object([
            ("mode", "KeepLocalTransform".into()),
            ("siblingIndex", EditorHostValue::U64(0)),
        ])
    };
    succeeds(
        &mut host,
        EditorHostRequest::new(REPARENT)
            .with_argument("node", family.last.as_str().into())
            .with_argument("newParent", family.root.as_str().into())
            .with_argument("options", options()),
    );
    let after = nodes(&host);
    assert_eq!(
        children_of(&host, Some(&family.root)),
        [family.last.clone(), family.first.clone(), family.middle.clone()]
    );
    clear_history(&mut host);

    let reparent = serde_json::json!({
        "kind": "ReparentNode", "label": "Move first", "node": family.last, "previousParent": family.root,
        "newParent": family.root, "options": { "mode": "KeepLocalTransform", "siblingIndex": 0 }
    });
    succeeds(&mut host, record(reparent, Some(&snapshot)));
    assert_eq!(host.session.snapshot().undo_label, "Move first");
    undo(&mut host);
    assert_eq!(nodes(&host), before);
    redo(&mut host);
    assert_eq!(nodes(&host), after);
}

/// Recording a node moved to an index under another parent puts the node
/// back exactly. The other children of the new parent keep their sequence,
/// numbered without gaps as the move numbered them, and redo is exact.
#[test]
fn record_reparent_node_into_another_parent_keeps_its_childrens_sequence() {
    let (_temp, _project_dir, mut host) = open_project();
    let family = family(&mut host);
    let moved = general_node(&mut host, "Moved", None);
    clear_history(&mut host);
    let before = nodes(&host);
    let roots = children_of(&host, None);
    let snapshot = capture(&mut host, &moved);
    let options = || {
        object([
            ("mode", "KeepLocalTransform".into()),
            ("siblingIndex", EditorHostValue::U64(3)),
        ])
    };
    succeeds(
        &mut host,
        EditorHostRequest::new(REPARENT)
            .with_argument("node", moved.as_str().into())
            .with_argument("newParent", family.root.as_str().into())
            .with_argument("options", options()),
    );
    let after = nodes(&host);
    clear_history(&mut host);

    let reparent = serde_json::json!({
        "kind": "ReparentNode", "label": "Move in", "node": moved, "previousParent": null,
        "newParent": family.root, "options": { "mode": "KeepLocalTransform", "siblingIndex": 3 }
    });
    succeeds(&mut host, record(reparent, Some(&snapshot)));
    undo(&mut host);
    let undone = nodes(&host);
    let node = |nodes: &[Node], id: &str| nodes.iter().find(|node| node.id == id).cloned().unwrap();
    assert_eq!(node(&undone, &moved), node(&before, &moved));
    assert_eq!(children_of(&host, None), roots);
    let kept = [&family.first, &family.middle, &family.last];
    assert_eq!(children_of(&host, Some(&family.root)), kept.map(String::clone));
    assert_eq!(kept.map(|id| node(&before, id).order), [0, 2, 3]);
    assert_eq!(kept.map(|id| node(&undone, id).order), [0, 1, 2]);
    redo(&mut host);
    assert_eq!(nodes(&host), after);
}

/// A snapshot-backed record is refused without its snapshot, with one of
/// another node, and with a previous parent the snapshot does not hold.
#[test]
fn record_refuses_a_snapshot_that_does_not_cover_its_node() {
    let (_temp, _project_dir, mut host) = open_project();
    let family = family(&mut host);
    let of_middle = capture(&mut host, &family.middle);
    let of_last = capture(&mut host, &family.last);
    let delete = || {
        serde_json::json!({
            "kind": "DeleteNode", "label": "Drop middle", "node": family.middle,
            "options": { "keepChildren": false }
        })
    };
    let reparent = |previous: serde_json::Value| {
        serde_json::json!({
            "kind": "ReparentNode", "label": "Move out", "node": family.middle, "previousParent": previous,
            "newParent": null, "options": { "mode": "KeepLocalTransform" }
        })
    };

    for operation in [delete(), reparent(family.root.clone().into())] {
        let error = refused(&mut host, record(operation.clone(), None));
        assert_eq!(error.kind, EditorHostErrorKind::InvalidArguments);
        assert!(error.message.contains("requires 'previousSnapshot'"), "{error:?}");

        let error = refused(&mut host, record(operation.clone(), Some(&"snapshot".into())));
        assert_eq!(error.kind, EditorHostErrorKind::InvalidArguments);
        assert!(error.message.contains("is no node snapshot"), "{error:?}");

        let error = refused(&mut host, record(operation, Some(&of_last)));
        assert_eq!(error.kind, EditorHostErrorKind::InvalidArguments);
        assert!(
            error.message.contains(&format!("of node '{}'", family.last)),
            "{error:?}"
        );
        assert!(
            error.message.contains(&format!("of node '{}' is", family.middle)),
            "{error:?}"
        );
    }

    for previous in [serde_json::Value::Null, family.last.clone().into()] {
        let error = refused(&mut host, record(reparent(previous), Some(&of_middle)));
        assert_eq!(error.kind, EditorHostErrorKind::InvalidArguments);
        assert!(error.message.contains("as 'previousParent'"), "{error:?}");
        assert!(
            error.message.contains(&format!("holds node '{}'", family.root)),
            "{error:?}"
        );
    }
}

/// A record whose edit the session does not hold is refused: its redo
/// would not land where the world is.
#[test]
fn record_refuses_a_node_edit_that_was_not_applied() {
    let (_temp, _project_dir, mut host) = open_project();
    general_node(&mut host, "Other", None);
    let family = family(&mut host);
    let snapshot = capture(&mut host, &family.middle);
    let delete = serde_json::json!({
        "kind": "DeleteNode", "label": "Drop middle", "node": family.middle,
        "options": { "keepChildren": false }
    });
    let error = refused(&mut host, record(delete.clone(), Some(&snapshot)));
    assert_eq!(error.kind, EditorHostErrorKind::Validation);
    assert!(
        error.message.contains("its redo must reproduce the current world"),
        "{error:?}"
    );

    succeeds(
        &mut host,
        EditorHostRequest::new(DELETE).with_argument("node", family.root.as_str().into()),
    );
    clear_history(&mut host);
    let error = refused(&mut host, record(delete, Some(&snapshot)));
    assert_eq!(error.kind, EditorHostErrorKind::Validation);
    assert!(error.message.contains("cannot be put back"), "{error:?}");
}

fn listener() -> EditorHostValue {
    object([
        ("stableId", "acacia.audio.AudioListener".into()),
        ("displayName", "Audio Listener".into()),
    ])
}

fn remove_component(node: &str, component: EditorHostValue, snapshot: Option<&EditorHostValue>) -> EditorHostRequest {
    let mut fields = std::collections::BTreeMap::from([
        ("kind".to_string(), EditorHostValue::from("RemoveComponent")),
        ("label".to_string(), "Drop component".into()),
        ("node".to_string(), node.into()),
        ("componentType".to_string(), component),
    ]);
    if let Some(snapshot) = snapshot {
        fields.insert("previousSnapshot".to_string(), snapshot.clone());
    }
    EditorHostRequest::new(RECORD).with_argument("operation", EditorHostValue::Object(fields))
}

/// Recording a removed component with the capture from before puts that
/// component back with its values, and redo removes it again.
#[test]
fn record_remove_component_puts_the_component_back_with_its_values() {
    let (mut host, node) = audio_listener_host();
    let before = nodes(&host);
    let snapshot = capture(&mut host, &node);
    succeeds(
        &mut host,
        EditorHostRequest::new(REMOVE_COMPONENT)
            .with_argument("node", node.as_str().into())
            .with_argument("componentType", listener()),
    );
    let after = nodes(&host);
    assert_ne!(after, before);
    clear_history(&mut host);

    let error = refused(&mut host, remove_component(&node, listener(), None));
    assert_eq!(error.kind, EditorHostErrorKind::InvalidArguments);
    assert!(error.message.contains("requires 'previousSnapshot'"), "{error:?}");
    let unknown = uuid::Uuid::new_v4().to_string();
    let error = refused(&mut host, remove_component(&unknown, listener(), Some(&snapshot)));
    assert_eq!(error.kind, EditorHostErrorKind::Validation);
    assert!(error.message.contains("is not in the world"), "{error:?}");

    succeeds(&mut host, remove_component(&node, listener(), Some(&snapshot)));
    assert_eq!(nodes(&host), after, "record leaves the edit as it is");
    assert_eq!(host.session.snapshot().undo_label, "Drop component");
    undo(&mut host);
    assert_eq!(nodes(&host), before);
    redo(&mut host);
    assert_eq!(nodes(&host), after);
}

/// A snapshot that does not hold the component cannot put it back.
#[test]
fn record_remove_component_refuses_a_snapshot_without_the_component() {
    let (mut host, node) = audio_listener_host();
    succeeds(
        &mut host,
        EditorHostRequest::new(REMOVE_COMPONENT)
            .with_argument("node", node.as_str().into())
            .with_argument("componentType", listener()),
    );
    clear_history(&mut host);
    let late = capture(&mut host, &node);
    let error = refused(&mut host, remove_component(&node, listener(), Some(&late)));
    assert_eq!(error.kind, EditorHostErrorKind::Validation);
    assert!(error.message.contains("cannot be put back"), "{error:?}");
    assert!(error.message.contains("AudioListener"), "{error:?}");
}

/// A world with one instance whose source gives its root a component and
/// a child: the ids of the instance root and of that child.
fn instance_host() -> (EditorFixture, String, String) {
    let root = uuid::Uuid::from_u128(0xF02);
    let child = acacia_node::remap_descendant_id(root, uuid::Uuid::from_u128(0x702)).to_string();
    let state = crate::state::tests::instance_with_moved_child();
    let mut host = EditorFixture::with_session(EditorSession::from_state(state));
    clear_history(&mut host);
    (host, root.to_string(), child)
}

/// A node an instance expands is held by the instance's root, so that is
/// what its capture holds, and a removal there returns with the root's
/// overrides as captured.
#[test]
fn record_remove_component_on_an_instance_restores_its_roots_overrides() {
    let (mut host, root, child) = instance_host();
    let before = nodes(&host);
    let snapshot = capture(&mut host, &root);
    assert_eq!(
        capture(&mut host, &child),
        snapshot,
        "the root holds what its instance expands"
    );
    let sample = || EditorHostValue::from("acacia.test.TypedSample");
    succeeds(
        &mut host,
        EditorHostRequest::new(REMOVE_COMPONENT)
            .with_argument("node", root.as_str().into())
            .with_argument("componentType", sample()),
    );
    let after = nodes(&host);
    assert_ne!(after, before);
    clear_history(&mut host);

    succeeds(&mut host, remove_component(&root, sample(), Some(&snapshot)));
    undo(&mut host);
    assert_eq!(nodes(&host), before);
    redo(&mut host);
    assert_eq!(nodes(&host), after);
}

/// A component removed from a node an instance expands returns the same
/// way: the instance's root holds it, in its overrides.
#[test]
fn record_remove_component_on_an_instance_member_restores_its_roots_overrides() {
    let (mut host, _root, child) = instance_host();
    let sample = || EditorHostValue::from("acacia.test.TypedSample");
    let component_route = |api: &str| {
        EditorHostRequest::new(api)
            .with_argument("node", child.as_str().into())
            .with_argument("componentType", sample())
    };
    succeeds(
        &mut host,
        component_route("Acacia.Editor.Session.Inspector.AttachComponent"),
    );
    clear_history(&mut host);
    let before = nodes(&host);
    let snapshot = capture(&mut host, &child);
    succeeds(&mut host, component_route(REMOVE_COMPONENT));
    let after = nodes(&host);
    assert_ne!(after, before);
    clear_history(&mut host);

    succeeds(&mut host, remove_component(&child, sample(), Some(&snapshot)));
    assert_eq!(host.session.snapshot().undo_label, "Drop component");
    undo(&mut host);
    assert_eq!(nodes(&host), before);
    redo(&mut host);
    assert_eq!(nodes(&host), after);
}

/// A snapshot whose node cannot sit under the parent it names is not put
/// back.
#[test]
fn record_refuses_a_snapshot_that_breaks_the_hierarchy() {
    let solid = uuid::Uuid::new_v4().to_string();
    let flat = uuid::Uuid::new_v4().to_string();
    let mut state = EditorState::default();
    state.set_nodes(vec![
        Node::new(solid.clone(), "Solid"),
        Node::new(flat.clone(), "Flat")
            .with_transform_2d(acacia_node::TransformData2D::default())
            .with_order(1),
    ]);
    let mut host = EditorFixture::with_session(EditorSession::from_state(state));
    let EditorHostValue::Object(mut snapshot) = capture(&mut host, &flat) else {
        panic!("a snapshot is an object");
    };
    snapshot.insert("parent".to_string(), solid.as_str().into());
    succeeds(
        &mut host,
        EditorHostRequest::new(DELETE).with_argument("node", flat.as_str().into()),
    );
    clear_history(&mut host);

    let delete = serde_json::json!({
        "kind": "DeleteNode", "label": "Drop flat", "node": flat, "options": { "keepChildren": false }
    });
    let error = refused(&mut host, record(delete, Some(&EditorHostValue::Object(snapshot))));
    assert_eq!(error.kind, EditorHostErrorKind::Validation);
    assert!(error.message.contains("cannot be put back"), "{error:?}");
    assert!(error.message.contains("cannot reparent"), "{error:?}");
}

/// A delete or reparent of a node an instance expands cannot be recorded
/// from its capture, which is of the instance's root and not of the node.
#[test]
fn record_refuses_to_delete_or_reparent_from_the_capture_of_an_expanded_node() {
    let (mut host, root, child) = instance_host();
    let snapshot = capture(&mut host, &child);
    let delete = serde_json::json!({
        "kind": "DeleteNode", "label": "Drop child", "node": child, "options": { "keepChildren": false }
    });
    let reparent = serde_json::json!({
        "kind": "ReparentNode", "label": "Move child", "node": child, "previousParent": root,
        "newParent": null, "options": { "mode": "KeepLocalTransform" }
    });
    for operation in [delete, reparent] {
        let error = refused(&mut host, record(operation, Some(&snapshot)));
        assert_eq!(error.kind, EditorHostErrorKind::InvalidArguments);
        assert!(error.message.contains(&format!("of node '{root}'")), "{error:?}");
        assert!(error.message.contains(&format!("of node '{child}' is")), "{error:?}");
    }
}

/// Executing an operation never reads its snapshot.
#[test]
fn execute_ignores_a_snapshot() {
    let (_temp, _project_dir, mut host) = open_project();
    let family = family(&mut host);
    let of_last = capture(&mut host, &family.last);
    let delete = serde_json::json!({
        "kind": "DeleteNode", "label": "Drop middle", "node": family.middle,
        "options": { "keepChildren": false }
    });
    succeeds(&mut host, request(EXECUTE, delete, Some(&of_last)));
    assert_eq!(children_of(&host, Some(&family.root)), [family.first, family.last]);
    assert_eq!(host.session.snapshot().undo_label, "Drop middle");
}
