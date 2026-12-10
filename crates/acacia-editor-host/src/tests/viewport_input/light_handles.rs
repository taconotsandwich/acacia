//! A drag of a light handle previews the light field in the World View and
//! writes it once, on release, through the property-edit path; Escape puts
//! it back.

use acacia_editor::session::EditorSession;
use acacia_editor::state::NodeDimension;

use super::*;
use crate::render_coordinator::{RenderCoordinator, VisibleRenderers};
use crate::test_support::world_view::TestWorldView;
use crate::world_view::light_handles::LightEdit;

/// A session holding one point light, and its node id.
fn lamp_session() -> (EditorSession, String) {
    let mut manifest = crate::test_support::builtin_manifest_with_camera_3d();
    let mut light = acacia_api_desc::ComponentDescriptor::new(
        acacia_api_desc::DescriptorKey::new("acacia.render3d.PointLight3D").unwrap(),
        "PointLight3D",
        acacia_api_desc::ComponentDimension::Requires3D,
    );
    light.fields.push(acacia_api_desc::FieldDescriptor::new(
        "range",
        acacia_api_desc::FieldType::F32,
    ));
    manifest.components.push(light);
    let mut session = EditorSession::new();
    assert!(session.new_world(None).is_success());
    session.set_component_manifest(manifest);
    let (result, id) = session.create_node_with_preset("Lamp", &["PointLight3D"], NodeDimension::D3);
    assert!(result.is_success(), "{}", result.message);
    (session, id.unwrap())
}

/// A viewport whose light handle on `node` grabs the point range at 20.
fn render(node: &str) -> RenderCoordinator {
    let mut viewport = TestWorldView::new(64, 64);
    viewport.light_handle = Some(LightEdit {
        node: node.to_owned(),
        component: "PointLight3D",
        field: "range",
        value: 20.0,
    });
    RenderCoordinator::new(
        Some(VisibleRenderers {
            viewport: Box::new(viewport),
            asset_preview: Box::new(TestWorldView::new(1, 1)),
            game_view: Box::new(TestWorldView::new(1, 1)),
        }),
        0,
    )
}

fn press(pressed: bool) -> ViewportPointer<'static> {
    ViewportPointer {
        button: "left",
        pressed,
        cancelled: false,
        alt: false,
        additive: false,
        box_select: BoxSelectMode::Replace,
        position: [0.0, 0.0],
        buffer_position: [0.0, 0.0],
    }
}

fn range(session: &EditorSession, node: &str) -> Option<acacia_binary::Value> {
    let nodes = session.snapshot().nodes;
    let lamp = nodes.iter().find(|candidate| candidate.id == node)?;
    lamp.components.get("PointLight3D")?.as_table()?.get("range").cloned()
}

#[test]
fn a_light_handle_drag_writes_its_field_once_on_release_as_one_undo_step() {
    let (mut session, lamp) = lamp_session();
    let render = render(&lamp);
    let before = range(&session, &lamp);
    let mut input = ViewportInput::default();

    assert!(input.pointer_event(&mut session, &render, press(true)).is_none());
    assert_eq!(input.drag_mode(), Some(DragMode::Light), "the handle takes the press");
    assert!(
        input
            .move_pointer(&mut session, &render, [3.0, 0.0], [3.0, 0.0])
            .is_none()
    );
    assert!(
        input
            .move_pointer(&mut session, &render, [7.5, 0.0], [7.5, 0.0])
            .is_none()
    );
    assert_eq!(range(&session, &lamp), before, "a drag only previews in the World View");
    assert_eq!(input.camera_motion(9.0, 0.0), None, "a handle drag moves no camera");

    for pressed in [true, false] {
        let secondary = ViewportPointer {
            button: "right",
            ..press(pressed)
        };
        assert!(input.pointer_event(&mut session, &render, secondary).is_none());
        assert_eq!(input.drag_mode(), Some(DragMode::Light));
        assert_eq!(range(&session, &lamp), before);
    }

    let result = input
        .pointer_event(&mut session, &render, press(false))
        .expect("an edit");
    assert!(result.is_success(), "{}", result.message);
    assert_eq!(input.drag_mode(), None);
    assert_eq!(range(&session, &lamp), Some(acacia_binary::Value::Float(7.5)));

    assert!(session.undo().is_success());
    assert_eq!(range(&session, &lamp), before, "one undo takes the whole drag back");
}

#[test]
fn a_light_handle_released_where_it_was_grabbed_writes_nothing() {
    let (mut session, lamp) = lamp_session();
    let render = render(&lamp);
    let mut input = ViewportInput::default();
    assert!(input.pointer_event(&mut session, &render, press(true)).is_none());
    assert!(
        input
            .move_pointer(&mut session, &render, [20.0, 0.0], [20.0, 0.0])
            .is_none()
    );
    assert!(input.pointer_event(&mut session, &render, press(false)).is_none());
    assert_eq!(input.drag_mode(), None);
}

#[test]
fn escape_puts_a_dragged_light_handle_back() {
    let (mut session, lamp) = lamp_session();
    let render = render(&lamp);
    let before = range(&session, &lamp);
    let mut input = ViewportInput::default();
    assert!(input.pointer_event(&mut session, &render, press(true)).is_none());
    assert!(
        input
            .move_pointer(&mut session, &render, [7.5, 0.0], [7.5, 0.0])
            .is_none()
    );
    assert!(input.cancel_interaction(&mut session, &render).is_none());
    assert_eq!(input.drag_mode(), None);
    assert_eq!(
        render.end_light_drag(true),
        None,
        "Escape let go of the handle in the World View"
    );
    assert!(input.pointer_event(&mut session, &render, press(false)).is_none());
    assert_eq!(range(&session, &lamp), before);
}
