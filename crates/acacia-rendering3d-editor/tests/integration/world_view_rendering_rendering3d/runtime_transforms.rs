use acacia_editor_test_support::world_view::node_3d;
use acacia_editor_test_support::world_view::test_world;
use acacia_gizmos::{GizmoConfigStore, GizmoPrimitiveBatch, GizmoRenderFrame, Gizmos3D};
use acacia_rendering_editor::viewport::ViewportRenderer;
use uuid::Uuid;

/// Regression coverage for dogfood E1 (gizmo staleness after an inspector
/// transform edit): `reload_world` -- the call `reflect_world_to_viewport`
/// makes after every inspector edit -- must leave the reloaded entity's
/// `WorldTransform3D` resolvable immediately, with no engine tick in
/// between, so `update_gizmo` (which always runs pre-tick; see
/// `rendering.rs`) can draw the gizmo on the very next call.
#[test]
fn gizmo_follows_the_node_immediately_after_a_reload_world_transform_edit() {
    crate::initialize_editor_registry();
    let id = Uuid::new_v4();
    let before = test_world(vec![node_3d(id, [0.0, 0.0, 0.0])]);
    let after_edit = test_world(vec![node_3d(id, [2.5, 0.0, 0.0])]);

    let mut renderer = ViewportRenderer::new(256, 256);
    renderer.set_world(&before).unwrap();
    renderer.set_selection(&[id.to_string()]);
    renderer.update_gizmo();
    let mut initial = GizmoPrimitiveBatch::default();
    acacia_gizmos::engine::collect_gizmos_3d(
        &renderer.app.world.resource::<Gizmos3D>(),
        &GizmoConfigStore::new(),
        &mut initial,
    );
    assert!(!initial.is_empty(), "gizmo should be visible for the initial selection");

    // Simulate the inspector committing a transform edit: clear previous frame's
    // immediate draw, reload the world, and draw again with no engine tick.
    acacia_gizmos::engine::tick_and_clear_gizmos_3d(&mut renderer.app.world.resource_mut::<Gizmos3D>(), 0.0);
    renderer.reload_world(&after_edit).unwrap();
    renderer.update_gizmo();

    let mut frame = GizmoRenderFrame::default();
    {
        let gizmos = renderer.app.world.resource::<Gizmos3D>();
        acacia_gizmos::engine::collect_gizmos_3d(&gizmos, &Default::default(), &mut frame.batch_3d);
    }
    assert!(
        !frame.batch_3d.segments.is_empty(),
        "gizmo must stay visible immediately after a reload_world transform edit"
    );
    assert!(
        frame.batch_3d.segments.iter().any(|s| s.b[0] > 2.5),
        "X handle should sit past the edited node position"
    );
}
