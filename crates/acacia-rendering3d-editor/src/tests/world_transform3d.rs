use acacia_editor::host::EditorHost;
use acacia_editor::session::EditorSession;
use acacia_editor::state::{EditorState, Node, NodeDimension};
use acacia_editor_protocol::{EditorHostRequest, EditorHostValue};

fn f64_vec(value: &EditorHostValue, name: &str) -> Vec<f64> {
    let EditorHostValue::Object(fields) = value else {
        panic!("expected object value");
    };
    let Some(EditorHostValue::List(values)) = fields.get(name) else {
        panic!("expected list field {name}");
    };
    values
        .iter()
        .map(|item| item.as_f64().expect("numeric component"))
        .collect()
}

#[test]
fn get_transform_3d_world_space_composes_the_parent_chain() {
    crate::initialize_editor_registry();
    let half = std::f32::consts::FRAC_PI_4;
    let turned = [0.0, 0.0, half.sin(), half.cos()];
    let parent = Node::new_with_dimension("parent", "Parent", NodeDimension::D3).with_transform(
        [10.0, 20.0, 30.0],
        turned,
        [2.0, 3.0, 4.0],
    );
    let mut child = Node::new_with_dimension("child", "Child", NodeDimension::D3).with_transform(
        [1.0, 2.0, 3.0],
        [0.0, 0.0, 0.0, 1.0],
        [5.0, 6.0, 7.0],
    );
    child.parent_id = Some("parent".into());
    let mut state = EditorState::default();
    state.new_world_with_root("assets/shape.node", NodeDimension::D3);
    state.set_nodes(vec![parent, child]);
    let mut session = EditorSession::from_state(state);

    for (world_space, position, scale, rotation) in [
        (false, [1.0, 2.0, 3.0], [5.0, 6.0, 7.0], [0.0, 0.0, 0.0, 1.0]),
        (true, [4.0, 22.0, 42.0], [10.0, 18.0, 28.0], turned),
    ] {
        let response = EditorHost::new().dispatch(
            &mut session,
            EditorHostRequest::new("Acacia.Editor.Session.WorldNodes.GetTransform3D")
                .with_argument("node", "child".into())
                .with_argument("worldSpace", world_space.into()),
        );
        assert!(response.is_success(), "{response:?}");
        let value = response.value.expect("3D transform");
        for (field, expected) in [("position", position), ("scale", scale)] {
            for (actual, expected) in f64_vec(&value, field).into_iter().zip(expected) {
                assert!((actual - expected).abs() < 1.0e-4, "{field}: {actual} != {expected}");
            }
        }
        let dot: f64 = f64_vec(&value, "rotation")
            .into_iter()
            .zip(rotation)
            .map(|(a, b)| a * f64::from(b))
            .sum();
        assert!((dot.abs() - 1.0).abs() < 1.0e-4);
    }
}

/// Reparenting with KeepWorldTransform gives the node the local transform
/// that keeps its world transform under the new parent, and undo puts back
/// the one it had.
#[test]
fn reparent_keeping_the_world_transform_leaves_the_node_where_it_was() {
    crate::initialize_editor_registry();
    let half = std::f32::consts::FRAC_PI_4;
    let turned = [0.0, 0.0, half.sin(), half.cos()];
    let root = Node::new_with_dimension("root", "Root", NodeDimension::D3);
    let mut parent = Node::new_with_dimension("parent", "Parent", NodeDimension::D3).with_transform(
        [10.0, 20.0, 30.0],
        turned,
        [2.0, 3.0, 4.0],
    );
    parent.parent_id = Some("root".into());
    let mut child = Node::new_with_dimension("child", "Child", NodeDimension::D3).with_transform(
        [1.0, 2.0, 3.0],
        [0.0, 0.0, 0.0, 1.0],
        [5.0, 5.0, 5.0],
    );
    child.parent_id = Some("parent".into());
    let mut state = EditorState::default();
    state.new_world_with_root("assets/shape.node", NodeDimension::D3);
    state.set_nodes(vec![root, parent, child]);
    let mut session = EditorSession::from_state(state);
    let transform = |session: &mut EditorSession, world_space: bool| {
        let response = EditorHost::new().dispatch(
            session,
            EditorHostRequest::new("Acacia.Editor.Session.WorldNodes.GetTransform3D")
                .with_argument("node", "child".into())
                .with_argument("worldSpace", world_space.into()),
        );
        assert!(response.is_success(), "{response:?}");
        let value = response.value.expect("3D transform");
        ["position", "rotation", "scale"].map(|field| f64_vec(&value, field))
    };
    let world = transform(&mut session, true);
    let local = transform(&mut session, false);

    let options = EditorHostValue::Object(std::collections::BTreeMap::from([(
        "mode".to_string(),
        EditorHostValue::String("KeepWorldTransform".to_string()),
    )]));
    let response = EditorHost::new().dispatch(
        &mut session,
        EditorHostRequest::new("Acacia.Editor.Session.WorldNodes.Reparent")
            .with_argument("node", "child".into())
            .with_argument("newParent", "root".into())
            .with_argument("options", options),
    );
    assert!(response.is_success(), "{response:?}");
    let close = |actual: &[Vec<f64>; 3], expected: &[Vec<f64>; 3]| {
        actual
            .iter()
            .flatten()
            .zip(expected.iter().flatten())
            .all(|(actual, expected)| (actual - expected).abs() < 1.0e-4)
    };
    let kept = transform(&mut session, false);
    assert!(close(&kept, &world), "{kept:?} != {world:?}");
    assert!(close(&transform(&mut session, true), &world));

    assert!(session.undo().is_success());
    assert!(close(&transform(&mut session, false), &local));
}
