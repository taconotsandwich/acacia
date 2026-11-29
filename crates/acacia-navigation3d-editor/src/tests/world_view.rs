use super::*;
use acacia_editor_host::world_view::contribution_view::ContributionView;
use acacia_navigation::debug::NavDebugConfig;

#[test]
fn navigation_overlay_state_defaults_off_and_updates_resource() {
    crate::initialize_editor_registry();
    let mut renderer = ContributionView::new(64, 64);

    assert!(!renderer.navigation_overlay_visible());
    assert!(!renderer.app.world.resource::<NavDebugConfig>().enabled);

    renderer.set_navigation_overlay_visible(true);

    assert!(renderer.navigation_overlay_visible());
    assert!(renderer.app.world.resource::<NavDebugConfig>().enabled);
}

#[test]
fn navigation_overlay_is_suppressed_outside_editor_3d_surface() {
    crate::initialize_editor_registry();
    let mut renderer = ContributionView::new(64, 64);
    renderer.set_navigation_overlay_visible(true);

    renderer.sync_navigation_overlay_state(WorldViewSurface::Runtime);
    assert!(!renderer.app.world.resource::<NavDebugConfig>().enabled);
    assert!(renderer.navigation_overlay_visible());

    renderer.sync_navigation_overlay_state(WorldViewSurface::Editor);
    assert!(renderer.app.world.resource::<NavDebugConfig>().enabled);

    renderer.set_view_mode(ViewportViewMode::D2);
    assert!(!renderer.app.world.resource::<NavDebugConfig>().enabled);
    assert!(renderer.navigation_overlay_visible());
}
