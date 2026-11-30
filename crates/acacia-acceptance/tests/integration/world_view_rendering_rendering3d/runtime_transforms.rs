use acacia_ecs::GlobalTransform3D;
use acacia_editor_test_support::world_view::node_3d;
use acacia_editor_test_support::world_view::test_world;
use acacia_rendering_editor::viewport::ViewportRenderer;
use acacia_rendering_editor::viewport::test_support::draws_mesh;
use uuid::Uuid;

use super::overlays;

/// Regression coverage for dogfood E1 (gizmo staleness after an inspector
/// transform edit): `reload_world` -- the call `reflect_world_to_viewport`
/// makes after every inspector edit -- must leave the reloaded entity's
/// `GlobalTransform3D` resolvable immediately, with no engine tick in
/// between, so `update_gizmo` (which always runs pre-tick; see
/// `rendering.rs`) can place and re-enable the gizmo on the very next call.
/// Goes through the real `load_node_file_into_world_with_sources` path
/// (unlike `gizmo_hidden_until_selection_then_follows_the_node`, which
/// synthesizes `GlobalTransform3D` directly via the `at`/`node_at` test
/// helpers and so never exercised this gap).
#[test]
fn gizmo_follows_the_node_immediately_after_a_reload_world_transform_edit() {
    crate::initialize_editor_registry();
    let id = Uuid::new_v4();
    let before = test_world(vec![node_3d(id, [0.0, 0.0, 0.0])]);
    let after_edit = test_world(vec![node_3d(id, [2.5, 0.0, 0.0])]);

    let mut renderer = ViewportRenderer::new(256, 256);
    renderer.set_world(&before).unwrap();
    renderer.set_selection(Some(id.to_string()));
    renderer.update_gizmo();
    for &e in &overlays(&renderer).gizmo_axes {
        assert!(
            draws_mesh(&renderer, e),
            "gizmo should be visible for the initial selection"
        );
    }

    // Simulate the inspector committing a transform edit: the reflect path
    // reloads the whole world from the (now-edited) authoring document, then
    // draws the gizmo -- both on the same frame, with no engine tick between
    // them (`update_gizmo` always runs pre-tick; see `rendering.rs`).
    renderer.reload_world(&after_edit).unwrap();
    renderer.update_gizmo();

    for &e in &overlays(&renderer).gizmo_axes {
        assert!(
            draws_mesh(&renderer, e),
            "gizmo must stay visible immediately after a reload_world transform edit"
        );
    }
    let x_pos = renderer
        .app
        .world
        .get_component::<GlobalTransform3D>(overlays(&renderer).gizmo_axes[0])
        .unwrap()
        .position;
    assert!(
        x_pos.x > 2.5,
        "X handle should sit past the edited node position, got {x_pos:?}"
    );
}
