use acacia_editor::dock::controller::DockState;
use acacia_editor::panels::ASSET_PREVIEW;
use acacia_editor::state::AssetEntry;
use acacia_editor_host::game_view_metrics::RenderBufferMetrics;
use acacia_editor_host::render_coordinator::RenderCoordinator;
use acacia_editor_host::render_coordinator::VIEWPORT_SETTLE_FRAME_REQUESTS;
use acacia_editor_host::render_coordinator::VisibleRenderers;
use acacia_rendering_editor::viewport::ViewportRenderer;
use acacia_rendering_editor::viewport::gpu_ready_or_skip;
use acacia_rendering_editor::viewport::test_support::first_frame::asset_preview_render;
use acacia_rendering_editor::viewport::test_support::first_frame::camera_and_sprite_session;
use acacia_rendering_editor::viewport::test_support::first_frame::camera_and_sprite_world;
use acacia_rendering_editor::viewport::test_support::first_frame::green_pixels;
use acacia_rendering_editor::viewport::test_support::first_frame::publish_green_sprite;
use acacia_rendering_editor::viewport::test_support::first_frame::session_selecting;
use acacia_rendering_editor::viewport::test_support::first_frame::tick;
use std::time::Duration;
use std::time::Instant;

#[test]
fn the_2d_view_frames_the_world_at_its_measured_size() {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    let sprite_id = publish_green_sprite(project.path());
    let mut session = camera_and_sprite_session(sprite_id);
    // The editor's renderers start at a 1x1 placeholder; the frontend reports
    // the real size some ticks later.
    let mut viewport = ViewportRenderer::new(1, 1);
    if !gpu_ready_or_skip(viewport.gpu_ready()) {
        return;
    }
    acacia_editor_host::viewport_startup::configure_viewport_project_assets(
        &mut viewport,
        project.path(),
    )
    .unwrap();
    let render = RenderCoordinator::new(
        Some(VisibleRenderers {
            viewport: Box::new(viewport),
            asset_preview: Box::new(ViewportRenderer::new(1, 1)),
            game_view: Box::new(ViewportRenderer::new(1, 1)),
        }),
        VIEWPORT_SETTLE_FRAME_REQUESTS,
    );
    let dock = DockState::new();
    assert!(dock.is_viewport_visible());

    tick(&render, &mut session, &dock, None, None);
    tick(
        &render,
        &mut session,
        &dock,
        Some(RenderBufferMetrics::new(64, 64, 1.0)),
        None,
    );

    let (pixels, width, height) = render.capture_viewport(None, None, None).unwrap();
    assert_eq!((width, height), (64, 64));
    // At zoom 1 and 100 pixels per unit the square spans x 40..56 and, with
    // +y up, rows 8..24.
    assert_eq!(
        green_pixels(&pixels, 64),
        (16 * 16, (40, 8, 56, 24)),
        "the sprite should be drawn at the measured size's framing"
    );
    render.shutdown();
}

#[test]
fn the_asset_preview_frames_a_2d_prefab_only_once_its_size_is_known() {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    let sprite_id = publish_green_sprite(project.path());
    let prefab = "assets/prefabs/marker.acacia";
    std::fs::create_dir_all(project.path().join("assets/prefabs")).unwrap();
    acacia_node::write_node_file(
        &project.path().join(prefab),
        &camera_and_sprite_world(sprite_id),
    )
    .unwrap();
    let mut session = session_selecting(
        project.path(),
        AssetEntry::new("marker", "marker", "acacia.node.nodeasset", prefab),
    );
    let Some((render, published)) = asset_preview_render(project.path()) else {
        return;
    };
    let mut dock = DockState::new();
    dock.select_panel(ASSET_PREVIEW);
    assert!(dock.is_asset_preview_visible());

    let unmeasured = tick(&render, &mut session, &dock, None, None);
    assert!(
        unmeasured.surfaces.asset_preview_frame.is_none(),
        "the Asset Preview drew before the frontend reported its size"
    );
    assert_eq!(render.asset_preview_size(), (1, 1));

    // A frame may be drawn before the sprite has loaded, so tick until one
    // with the sprite in it arrives.
    let gpu = acacia_rendering_editor::viewport_world::shared_test_gpu()
        .expect("the renderers run on a GPU");
    let measured = Some(RenderBufferMetrics::new(64, 64, 1.0));
    let deadline = Instant::now() + acacia_editor_test_support::world_view::TEST_CAPTURE_TIMEOUT;
    let mut pixels = Vec::new();
    while Instant::now() < deadline {
        let update = tick(&render, &mut session, &dock, None, measured);
        if let Some(frame) = update.surfaces.asset_preview_frame {
            assert_eq!((frame.width, frame.height), (64, 64));
            let frames = published
                .consumer()
                .expect("the Asset Preview published its frames");
            pixels =
                acacia_rendering_editor::viewport::test_support::texture_presentation::read_back(
                    &gpu, &frames,
                )
                .1;
            if green_pixels(&pixels, 64).0 > 0 {
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    // The same framing as the Viewport's: 100 pixels per unit at zoom 1.
    assert_eq!(
        green_pixels(&pixels, 64),
        (16 * 16, (40, 8, 56, 24)),
        "the preview should frame the prefab at the measured size"
    );
    render.shutdown();
}
