use acacia_core::Vector2;
use acacia_ecs::Transform2D;
use acacia_editor::host::EditorHost;
use acacia_editor::session::EditorSession;
use acacia_editor::state::{EditorState, Node, NodeDimension};
use acacia_editor_protocol::{EditorHostRequest, EditorHostValue};
use acacia_node::TransformData2D;

fn field<'a>(value: &'a EditorHostValue, name: &str) -> &'a EditorHostValue {
    let EditorHostValue::Object(fields) = value else {
        panic!("expected object value");
    };
    fields.get(name).expect("expected field")
}

fn f64_field(value: &EditorHostValue, name: &str) -> f64 {
    field(value, name).as_f64().expect("expected number field")
}

fn f64_vec(value: &EditorHostValue, name: &str) -> Vec<f64> {
    let EditorHostValue::List(values) = field(value, name) else {
        panic!("expected list field");
    };
    values
        .iter()
        .map(|item| item.as_f64().expect("numeric component"))
        .collect()
}

#[test]
fn world_transform_2d_composes_runtime_transforms_and_stops_at_general_parents() {
    crate::initialize_editor_registry();
    for general in [false, true] {
        let parent_transform = Transform2D::identity()
            .with_local_position(Vector2::new(2.0, 3.0))
            .with_local_rotation(0.4)
            .with_local_scale(Vector2::new(2.0, -3.0));
        let child_transform = Transform2D::identity()
            .with_local_position(Vector2::new(0.5, 0.2))
            .with_local_rotation(0.8)
            .with_local_scale(Vector2::new(-0.7, 1.1));
        let mut parent = Node::new_with_dimension(
            "parent",
            "Parent",
            if general {
                NodeDimension::General
            } else {
                NodeDimension::D2
            },
        );
        if !general {
            parent = parent.with_transform_2d(TransformData2D {
                position: parent_transform.local_position().to_array(),
                rotation: parent_transform.local_rotation(),
                scale: parent_transform.local_scale().to_array(),
            });
        }
        let mut child =
            Node::new_with_dimension("child", "Child", NodeDimension::D2).with_transform_2d(TransformData2D {
                position: child_transform.local_position().to_array(),
                rotation: child_transform.local_rotation(),
                scale: child_transform.local_scale().to_array(),
            });
        child.parent_id = Some("parent".into());
        let mut state = EditorState::default();
        state.new_world_with_root("assets/shape.node", NodeDimension::D2);
        state.set_nodes(vec![parent, child]);
        let mut session = EditorSession::from_state(state);
        let request = EditorHostRequest::new("Acacia.Editor.Session.WorldNodes.GetTransform2D")
            .with_argument("node", "child".into())
            .with_argument("worldSpace", true.into());
        let response = EditorHost::new().dispatch(&mut session, request);
        assert!(response.is_success(), "{response:?}");
        let value = response.value.unwrap();
        let expected = if general {
            child_transform.to_world()
        } else {
            parent_transform.to_world().combined_with_local(&child_transform)
        };
        for (actual, expected) in f64_vec(&value, "position")
            .into_iter()
            .zip(expected.position().to_array())
        {
            assert!((actual - f64::from(expected)).abs() < 0.0001);
        }
        for (actual, expected) in f64_vec(&value, "scale").into_iter().zip(expected.scale().to_array()) {
            assert!((actual - f64::from(expected)).abs() < 0.0001);
        }
        assert!((f64_field(&value, "rotation") - f64::from(expected.rotation())).abs() < 0.0001);
    }
}

fn transform_2d(session: &mut EditorSession, world_space: bool) -> Vec<f64> {
    let request = EditorHostRequest::new("Acacia.Editor.Session.WorldNodes.GetTransform2D")
        .with_argument("node", "child".into())
        .with_argument("worldSpace", world_space.into());
    let response = EditorHost::new().dispatch(session, request);
    assert!(response.is_success(), "{response:?}");
    let value = response.value.unwrap();
    let mut transform = f64_vec(&value, "position");
    transform.push(f64_field(&value, "rotation"));
    transform.extend(f64_vec(&value, "scale"));
    transform
}

/// Reparenting a 2D node with KeepWorldTransform gives it the local
/// transform that keeps its world transform under the new parent, and undo
/// puts back the one it had.
#[test]
fn reparent_keeping_the_world_transform_leaves_a_2d_node_where_it_was() {
    crate::initialize_editor_registry();
    let data = |position: [f32; 2], rotation: f32, scale: [f32; 2]| TransformData2D {
        position,
        rotation,
        scale,
    };
    let root = Node::new_with_dimension("root", "Root", NodeDimension::D2);
    let mut parent = Node::new_with_dimension("parent", "Parent", NodeDimension::D2).with_transform_2d(data(
        [2.0, 3.0],
        0.4,
        [2.0, 2.0],
    ));
    parent.parent_id = Some("root".into());
    let mut child = Node::new_with_dimension("child", "Child", NodeDimension::D2).with_transform_2d(data(
        [0.5, 0.2],
        0.8,
        [1.5, 1.5],
    ));
    child.parent_id = Some("parent".into());
    let mut state = EditorState::default();
    state.new_world_with_root("assets/shape.node", NodeDimension::D2);
    state.set_nodes(vec![root, parent, child]);
    let mut session = EditorSession::from_state(state);
    let world = transform_2d(&mut session, true);
    let local = transform_2d(&mut session, false);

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
    let close = |actual: &[f64], expected: &[f64]| {
        actual.len() == expected.len()
            && actual
                .iter()
                .zip(expected)
                .all(|(actual, expected)| (actual - expected).abs() < 0.0001)
    };
    let kept = transform_2d(&mut session, false);
    assert!(close(&kept, &world), "{kept:?} != {world:?}");
    assert!(close(&transform_2d(&mut session, true), &world));

    assert!(session.undo().is_success());
    assert!(close(&transform_2d(&mut session, false), &local));
}
