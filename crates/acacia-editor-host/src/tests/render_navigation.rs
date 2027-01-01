use super::*;
use crate::render_coordinator::VisibleRenderers;
use crate::test_support::world_view::TestWorldView;
use acacia_core::Vector3;

#[test]
fn a_gizmo_drag_update_gives_the_dragged_pose_and_the_active_node() {
    let pose = NodePose3D {
        position: Vector3::new(1.0, 2.0, 3.0),
        ..NodePose3D::IDENTITY
    };
    let mut viewport = TestWorldView::new(1, 1);
    viewport.gizmo_drag = Some(pose);
    let render = RenderCoordinator::new(
        Some(VisibleRenderers {
            viewport: Box::new(viewport),
            asset_preview: Box::new(TestWorldView::new(1, 1)),
            game_view: Box::new(TestWorldView::new(1, 1)),
        }),
        0,
    );
    render.set_viewport_selection(&["first".to_owned(), "active".to_owned()]);

    assert_eq!(
        render.update_gizmo_drag(4.0, 5.0),
        (Some(pose), Some("active".to_owned()))
    );
    render.shutdown();
}
