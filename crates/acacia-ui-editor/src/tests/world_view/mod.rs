use acacia_core::AssetId;
use acacia_editor::play::PlayUiCanvasSnapshot;
use acacia_editor_host::world_view::contribution_view::ContributionView;
use acacia_editor_test_support::ui_fixtures::{
    PREVIEW_PICK_FIXTURE, approx2, approx4, drive_preview_ui_systems, loaded_ui_document,
    preview_canvas_state, preview_element_rect, preview_normalized_center, screen_space_canvas,
};
use acacia_loader::Handle;
use uuid::Uuid;

mod runtime_ui;
mod ui_selection;

#[cfg(feature = "rendering2d")]
#[test]
fn world_space_canvas_2d_surface_detects_local_placement_before_tick() {
    let mut r = ContributionView::new(256, 256);
    let placement = r.app.world.spawn();
    r.app.world.add_component(
        placement,
        acacia_ecs::LocalTransform2D {
            position: glam::Vec2::ZERO,
            rotation: 0.0,
            scale: glam::Vec2::ONE,
        },
    );
    let entity = r.app.world.spawn();
    r.app.world.add_component(
        entity,
        acacia_editor_test_support::ui_fixtures::world_space_canvas(placement, [2.0, 2.0], 0),
    );
    r.entity_to_node.insert(entity, "canvas".to_string());

    assert!(
        r.has_2d_editor_surface(),
        "asset preview must choose the 2D path before transform propagation runs"
    );
}
