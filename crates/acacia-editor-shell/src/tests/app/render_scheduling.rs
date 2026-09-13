use crate::viewport_contract::ViewportDebugStats;
use acacia_editor_host::frame_diagnostics::viewport_content_ready;
use acacia_editor_host::render_coordinator::{
    consume_frame_request, editor_surface_should_render, request_frames,
    viewport_needs_startup_render,
};

#[test]
fn editor_surface_render_predicate_redraws_visible_live_frames() {
    assert!(
        editor_surface_should_render(false, true, 0, false, true),
        "a freshly stepped live frame must redraw a visible surface"
    );
    assert!(
        !editor_surface_should_render(false, true, 0, false, false),
        "an idle visible surface without requests should not redraw"
    );
    assert!(
        editor_surface_should_render(false, true, 1, false, false),
        "explicit frame requests still redraw"
    );
    assert!(
        editor_surface_should_render(false, true, 0, true, false),
        "resize redraws even without a live frame"
    );
    assert!(
        !editor_surface_should_render(false, false, 1, true, true),
        "hidden non-continuous surfaces stay idle"
    );
    assert!(
        editor_surface_should_render(true, false, 0, false, false),
        "continuous drivers such as profiler capture can render while hidden"
    );
}

#[test]
fn startup_render_predicate_preserves_loading_and_readiness_behavior() {
    let idle = ViewportDebugStats::default();
    assert!(!viewport_needs_startup_render(&idle));
    assert!(viewport_content_ready(&idle));

    let loading = ViewportDebugStats {
        asset_loading: 1,
        ..ViewportDebugStats::default()
    };
    assert!(viewport_needs_startup_render(&loading));
    assert!(!viewport_content_ready(&loading));

    let loading_with_failure = ViewportDebugStats {
        asset_loading: 1,
        asset_failed: 1,
        asset_preload_sprites: 1,
        ..ViewportDebugStats::default()
    };
    assert!(viewport_needs_startup_render(&loading_with_failure));
    assert!(!viewport_content_ready(&loading_with_failure));

    let failed = ViewportDebugStats {
        asset_failed: 1,
        asset_preload_sprites: 1,
        ..ViewportDebugStats::default()
    };
    assert!(!viewport_needs_startup_render(&failed));
    assert!(!viewport_content_ready(&failed));

    let missing = ViewportDebugStats {
        asset_missing: 1,
        asset_preload_tilesets: 1,
        ..ViewportDebugStats::default()
    };
    assert!(!viewport_needs_startup_render(&missing));
    assert!(!viewport_content_ready(&missing));

    let sprite_pending = ViewportDebugStats {
        asset_preload_sprites: 1,
        ..ViewportDebugStats::default()
    };
    assert!(viewport_needs_startup_render(&sprite_pending));
    assert!(!viewport_content_ready(&sprite_pending));

    let sprite_ready = ViewportDebugStats {
        asset_preload_sprites: 1,
        prepared_viewable_atlases: 1,
        ..ViewportDebugStats::default()
    };
    assert!(!viewport_needs_startup_render(&sprite_ready));
    assert!(viewport_content_ready(&sprite_ready));

    let tiles_ready = ViewportDebugStats {
        asset_preload_tilesets: 1,
        prepared_tile_viewable_atlases: 1,
        ..ViewportDebugStats::default()
    };
    assert!(!viewport_needs_startup_render(&tiles_ready));
    assert!(viewport_content_ready(&tiles_ready));
}

#[test]
fn render_request_demand_coalesces_and_consumes_without_loss() {
    let mut pending = 0;
    request_frames(&mut pending, 3);
    assert_eq!(pending, 3);

    request_frames(&mut pending, 1);
    assert_eq!(
        pending, 3,
        "a smaller request must not consume redraw budget"
    );

    request_frames(&mut pending, 8);
    assert_eq!(pending, 8, "a larger request must extend redraw budget");

    request_frames(&mut pending, 4);
    assert_eq!(pending, 8, "coalescing must retain the maximum request");

    let mut single = 1;
    consume_frame_request(&mut single, false);
    assert_eq!(single, 0, "an idle surface consumes one requested frame");
    consume_frame_request(&mut single, false);
    assert_eq!(single, 0, "frame request consumption must not underflow");

    let mut continuous = 5;
    consume_frame_request(&mut continuous, true);
    assert_eq!(
        continuous, 5,
        "continuous rendering must retain explicit pending demand"
    );
}
