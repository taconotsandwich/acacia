//! End-to-end GPU pixel and pointer-click tests for `CanvasFrameMode::CameraFrame`
//! framing a `ScreenSpaceOverlay` canvas inside a 320x180 pixel-perfect camera's
//! active area across pillarbox, letterbox, and fractional HiDPI window scales.

use acacia_app::{App, DefaultPlugins, FrameExecution, SortLayer, SortOrder};
use acacia_core::{AssetId, Rect, Vector2, Vector2Int};
use acacia_ecs::transform2d::WorldTransform2D;
use acacia_gpu::{GpuDevice, TextureStore};
use acacia_loader::Handle;
use acacia_node::NodeAsset;
use acacia_render::{CameraClearMode, FrameTargetDescriptor, ScreenSize};
use acacia_render2d::{
    Camera2D, Camera2DJobsPlugin, PixelFramingMode, PixelScalingMode, PixelsPerUnit, RenderPlugin2D, SpritePlugin,
    SpriteRenderer,
};
use acacia_rhi::TextureUsages;
use acacia_shader::ShaderVariantCache;
use acacia_shader_test_support::{loaded, shader_backend};
use acacia_ui::{CanvasFrameMode, CanvasScaleMode, CanvasScreenMatchMode, RenderMode, UICanvas, UIPlugin};
use acacia_ui_mount::engine::UICanvasDocumentHandle;
use acacia_ui_mount::mounted::UIDocumentStore;
use acacia_ui_mount::systems::window_hit::{UICanvasTarget, hit_test_window};
use acacia_window::{PRIMARY_WINDOW_ID, WindowState};
use glam::Vec2;

use super::super::render2d_frame::{RENDER2D_REGISTRIES, white_atlas};
use super::super::shader_registry;

fn compile_ui(markup: &str) -> Handle<NodeAsset> {
    let manifest = acacia_ui_compiler::assemble_authoring_manifest(&[]).expect("authoring manifest");
    let full = format!("<!DOCTYPE html>{markup}");
    let doc = acacia_ui_compiler::compile_ui_document("tests/camera_frame.html", &full, &manifest)
        .unwrap_or_else(|error| panic!("UI markup failed to compile:\n{error}"));
    let handle = Handle::<NodeAsset>::new(AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&handle));
    assert!(acacia_loader::engine::handle_set_loaded(&handle, doc));
    handle
}

fn pixel_at(pixels: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
    let start = ((y * width + x) * 4) as usize;
    pixels[start..start + 4].try_into().unwrap()
}

struct FrameCase {
    label: &'static str,
    win_w: u32,
    win_h: u32,
    scale_factor: f64,
    framed_rect: [u32; 4],
    bar_probe: [u32; 2],
}

fn run_camera_frame_case(gpu: &GpuDevice, case: &FrameCase) {
    let registries: Vec<_> = [
        ("acacia-render", acacia_render::shader_registry::VARIANT_SETS),
        ("acacia-ui-paint", acacia_ui_paint::shader_registry::VARIANT_SETS),
    ]
    .into_iter()
    .chain(RENDER2D_REGISTRIES.iter().copied())
    .collect();
    let registry = shader_registry(registries);
    let shaders = acacia_shader_test_support::shared_library(&registry, shader_backend(gpu));

    let mut app = App::new();
    app.add_plugins(DefaultPlugins);
    app.add_resource(ShaderVariantCache::new(shaders));
    acacia_gpu::GpuPlugin::insert_device(&mut app, gpu.clone());
    app.add_resource(ScreenSize::new(case.win_w, case.win_h));
    app.add_resource(WindowState {
        width: case.win_w,
        height: case.win_h,
        scale_factor: case.scale_factor,
        ..WindowState::default()
    });
    app.add_resource(PixelsPerUnit::new(1.0));
    app.add_plugin(acacia_render::RenderCorePlugin);
    app.add_resource(acacia_render::AcaciaRenderer::new());
    app.add_plugin(SpritePlugin);
    app.add_plugin(RenderPlugin2D);
    app.add_plugin(Camera2DJobsPlugin);
    app.add_plugin(UIPlugin::with_overlay_target(acacia_render::FRAME_TARGET_GRAPH_OUTPUT));
    if app
        .world
        .get_resource::<acacia_render::engine::RhiRenderGraph>()
        .is_none()
    {
        app.add_resource(acacia_render::engine::RhiRenderGraph::new(case.win_w, case.win_h));
    }
    if app.world.get_resource::<acacia_gpu::BufferPool>().is_none() {
        app.add_resource(acacia_gpu::BufferPool::new());
    }
    if app.world.get_resource::<acacia_gpu::TexturePool>().is_none() {
        app.add_resource(acacia_gpu::TexturePool::new());
    }
    app.add_exclusive_system(acacia_ecs::Phase::Render, acacia_render::render_pipeline_system);
    acacia_render::config::assemble_default_renderers(&mut app.world).unwrap();

    let target = FrameTargetDescriptor::game_view(case.win_w, case.win_h)
        .with_debug_readback()
        .with_usage(TextureUsages::COPY_DST)
        .create(gpu, &mut app.world.resource_mut::<TextureStore>());
    app.add_resource(target.clone());

    // Blue world sprite filling the 320x180 virtual camera view.
    let atlas = white_atlas(&mut app, gpu);
    let sprite = loaded(acacia_render2d::engine::sprite_from_atlas(
        atlas,
        Rect::from_min_max(Vector2::ZERO, Vector2::splat(64.0)),
        Vec2::splat(0.5),
        1.0,
    ));
    let bg_sprite = app.world.spawn();
    app.world.add_component(
        bg_sprite,
        acacia_render2d::engine::sprite_renderer_from_handle(sprite)
            .with_color(acacia_core::Color::new(0.0, 0.0, 1.0, 1.0)),
    );
    app.world.add_component(
        bg_sprite,
        acacia_ecs::Transform2D::identity()
            .with_local_scale(Vector2::new(8.0, 8.0))
            .to_world(),
    );

    // 320x180 pixel-perfect main window camera leaving integer bars.
    let camera = app.world.spawn();
    app.world.add_component(
        camera,
        Camera2D::default()
            .with_clear_mode(CameraClearMode::SolidColor)
            .with_clear_color(acacia_core::Color::BLACK)
            .with_scaling_mode(PixelScalingMode::PixelPerfectViewport)
            .with_reference_resolution(Vector2Int::new(320, 180))
            .expect("valid reference resolution")
            .with_framing_mode(PixelFramingMode::Letterbox),
    );
    app.world.add_component(camera, WorldTransform2D::default());

    // Underlying Window-mode canvas covering the entire window (including bars).
    let underlay_doc = compile_ui(
        "<style>\
         html, body { margin: 0; padding: 0; width: 100%; height: 100%; }\
         #bg { position: absolute; left: 0; top: 0; width: 100%; height: 100%; background-color: #600060; }\
         </style><div id=\"bg\"></div>",
    );
    let underlay_canvas = app.world.spawn();
    app.world.add_component(
        underlay_canvas,
        UICanvas::default()
            .with_document_id_handle(underlay_doc)
            .with_mode(RenderMode::ScreenSpaceOverlay)
            .with_frame_mode(CanvasFrameMode::Window)
            .with_scale_mode(CanvasScaleMode::ConstantPixelSize)
            .with_sort_layer(SortLayer::new(1))
            .with_sort_order(SortOrder::new(0)),
    );

    // Framed HUD canvas with edge buttons at top-left (green) and bottom-right (yellow),
    // and target_camera = None so it follows the window's main camera.
    let hud_doc = compile_ui(
        "<style>\
         html, body { margin: 0; padding: 0; width: 100%; height: 100%; background-color: transparent; }\
         #left-edge { position: absolute; left: 0; top: 0; width: 20px; height: 20px; \
                      margin: 0; padding: 0; border: 0; border-radius: 0; background-color: #00ff00; }\
         #right-edge { position: absolute; right: 0; bottom: 0; width: 20px; height: 20px; \
                       margin: 0; padding: 0; border: 0; border-radius: 0; background-color: #ffff00; }\
         </style><button id=\"left-edge\"></button><button id=\"right-edge\"></button>",
    );
    let hud_canvas = app.world.spawn();
    app.world.add_component(
        hud_canvas,
        UICanvas::default()
            .with_document_id_handle(hud_doc)
            .with_mode(RenderMode::ScreenSpaceOverlay)
            .with_frame_mode(CanvasFrameMode::CameraFrame)
            .with_scale_mode(CanvasScaleMode::ScaleWithScreenSize)
            .with_reference_resolution(Vector2::new(320.0, 180.0))
            .with_screen_match_mode(CanvasScreenMatchMode::Expand)
            .with_integer_scale(true)
            .with_sort_layer(SortLayer::new(1))
            .with_sort_order(SortOrder::new(1)),
    );

    app.run_frame(FrameExecution::UpdateAndRender);
    assert!(
        target.render_result().is_ok(),
        "{}: frame render failed: {:?}",
        case.label,
        target.render_failure()
    );

    let pixels = {
        let textures = app.world.resource::<TextureStore>();
        pollster::block_on(acacia_gpu::read_texture_rgba8(
            gpu,
            textures.texture(target.texture).unwrap(),
            case.win_w,
            case.win_h,
        ))
    };

    let [fx, fy, fw, fh] = case.framed_rect;
    let [bx, by] = case.bar_probe;

    let store = app.world.resource::<UIDocumentStore>();
    let hud_state = store.get(hud_canvas).expect("HUD canvas mounted");
    assert_eq!(
        hud_state.last_layout_size,
        Some([320.0, 180.0]),
        "{}: framed integer-scaled HUD must lay out at 320x180, got {:?}",
        case.label,
        hud_state.last_layout_size
    );

    let left_edge_btn = hud_state
        .resolve(
            &app.world,
            hud_state.element_handle(&app.world, "left-edge").expect("left-edge"),
        )
        .expect("left-edge entity");
    let right_edge_btn = hud_state
        .resolve(
            &app.world,
            hud_state.element_handle(&app.world, "right-edge").expect("right-edge"),
        )
        .expect("right-edge entity");
    let underlay_state = store.get(underlay_canvas).expect("underlay canvas mounted");
    let bg_div = underlay_state
        .resolve(&app.world, underlay_state.element_handle(&app.world, "bg").expect("bg"))
        .expect("bg entity");

    // 1. Pixels: bars hold the underlay magenta; framed edges hold green and yellow;
    //    center holds the underlay magenta (since underlay draws over the 2D scene before HUD,
    //    and HUD body is transparent).
    let bar_px = pixel_at(&pixels, case.win_w, bx, by);
    let top_left_px = pixel_at(&pixels, case.win_w, fx, fy);
    let bottom_right_px = pixel_at(&pixels, case.win_w, fx + fw - 1, fy + fh - 1);
    let near_bar_px = if fx > 0 {
        pixel_at(&pixels, case.win_w, fx - 1, fy)
    } else {
        pixel_at(&pixels, case.win_w, fx, fy - 1)
    };
    let is_magenta = |px: [u8; 4]| px[0] > 70 && px[1] < 20 && px[2] > 70;
    let is_green = |px: [u8; 4]| px[0] < 20 && px[1] > 230 && px[2] < 20;
    let is_yellow = |px: [u8; 4]| px[0] > 230 && px[1] > 230 && px[2] < 20;
    assert!(
        is_magenta(bar_px) && is_magenta(near_bar_px),
        "{}: bar pixels ({bx},{by})={bar_px:?} and edge-bar={near_bar_px:?} must show underlay magenta",
        case.label
    );
    assert!(
        is_green(top_left_px) && is_yellow(bottom_right_px),
        "{}: framed edges ({fx},{fy})={top_left_px:?} and ({},{})={bottom_right_px:?} \
         must show green/yellow edge buttons",
        case.label,
        fx + fw - 1,
        fy + fh - 1,
    );

    // 2. Pointer hits: clicking at the inside edge hits the framed button;
    //    clicking on the bar misses the framed canvas and reaches the underlying Window canvas.
    let scale = case.scale_factor as f32;
    let top_left_hit = hit_test_window(
        &app.world,
        &store,
        PRIMARY_WINDOW_ID,
        [(fx as f32 + 0.5) / scale, (fy as f32 + 0.5) / scale],
    );
    assert_eq!(
        top_left_hit.as_ref().map(|hit| (hit.canvas, &hit.target)),
        Some((hud_canvas, &UICanvasTarget::Element(left_edge_btn))),
        "{}: click on top-left edge of framed area must hit #left-edge, got {top_left_hit:?}",
        case.label
    );

    let bottom_right_hit = hit_test_window(
        &app.world,
        &store,
        PRIMARY_WINDOW_ID,
        [
            (fx + fw) as f32 / scale - 0.5 / scale,
            (fy + fh) as f32 / scale - 0.5 / scale,
        ],
    );
    assert_eq!(
        bottom_right_hit.as_ref().map(|hit| (hit.canvas, &hit.target)),
        Some((hud_canvas, &UICanvasTarget::Element(right_edge_btn))),
        "{}: click on bottom-right edge of framed area must hit #right-edge, got {bottom_right_hit:?}",
        case.label
    );

    let bar_hit = hit_test_window(
        &app.world,
        &store,
        PRIMARY_WINDOW_ID,
        [(bx as f32 + 0.5) / scale, (by as f32 + 0.5) / scale],
    );
    assert_eq!(
        bar_hit.as_ref().map(|hit| (hit.canvas, &hit.target)),
        Some((underlay_canvas, &UICanvasTarget::Element(bg_div))),
        "{}: click on bar must pass through CameraFrame canvas to underlying Window canvas, got {bar_hit:?}",
        case.label
    );
}

#[test]
fn camera_frame_overlay_ui_matches_pixel_perfect_bars_and_edge_clicks() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };

    // Side bars (pillarbox): 320x180 @ 2x = 640x360 inside 720x360 -> x in [40..680].
    run_camera_frame_case(
        &gpu,
        &FrameCase {
            label: "pillarbox 720x360 @ 1.0x",
            win_w: 720,
            win_h: 360,
            scale_factor: 1.0,
            framed_rect: [40, 0, 640, 360],
            bar_probe: [20, 10],
        },
    );

    // Top and bottom bars (letterbox): 320x180 @ 2x = 640x360 inside 640x440 -> y in [40..400].
    run_camera_frame_case(
        &gpu,
        &FrameCase {
            label: "letterbox 640x440 @ 1.0x",
            win_w: 640,
            win_h: 440,
            scale_factor: 1.0,
            framed_rect: [0, 40, 640, 360],
            bar_probe: [10, 20],
        },
    );

    // Fractional scale 1.5x: 320x180 @ 3x = 960x540 inside 1000x600 -> [20..980, 30..570].
    run_camera_frame_case(
        &gpu,
        &FrameCase {
            label: "fractional 1000x600 @ 1.5x",
            win_w: 1000,
            win_h: 600,
            scale_factor: 1.5,
            framed_rect: [20, 30, 960, 540],
            bar_probe: [10, 35],
        },
    );
}
