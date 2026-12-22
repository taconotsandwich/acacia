use acacia_ecs::Transform2D;
use acacia_editor::host::EditorHost;
use acacia_editor::session::EditorSession;
use acacia_editor::state::{EditorState, Node, NodeDimension};
use acacia_editor_protocol::{EditorHostRequest, EditorHostValue};
use acacia_node::TransformData2D;
use glam::Vec2;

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
            .with_local_position(Vec2::new(2.0, 3.0))
            .with_local_rotation(0.4)
            .with_local_scale(Vec2::new(2.0, -3.0));
        let child_transform = Transform2D::identity()
            .with_local_position(Vec2::new(0.5, 0.2))
            .with_local_rotation(0.8)
            .with_local_scale(Vec2::new(-0.7, 1.1));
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
