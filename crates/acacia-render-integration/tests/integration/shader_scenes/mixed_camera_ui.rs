use acacia_app::{App, SortLayer, SortOrder};
use acacia_core::engine::EntityBits;
use acacia_core::engine::ToScript;
use acacia_core::{Color, Vector2, Vector2Int};
use acacia_ecs::transform2d::WorldTransform2D;
use acacia_ecs::{Entity, RenderLayers, WorldTransform3D};
use acacia_gizmos::{GizmoDepthMode, Gizmos3D};
use acacia_gpu::GpuDevice;
use acacia_render::{CameraClearMode, CameraViewport, FrameTarget};
use acacia_render2d::Camera2D;
use acacia_render3d::Camera3D;
use acacia_ui_paint::{
    BatchKind, ClipId, UIBatch, UICanvasDrawEntry, UIDrawList, UIGpuBuffers, UIOverlayDrawList, UIRectInstance,
    UIScreenCameraDrawList, UIWorldSpaceDrawList,
};

use super::mixed_camera_jobs::{Pixel, TEAL, TEAL_PIXEL, composed_mixed_app, look_at_z0_from_z111, pixel, render};
use super::render2d_camera_jobs::output_stage::{DEUTERANOPIA, shown, simulate_deuteranopia};

mod camera_frame;
mod formats;
#[cfg(feature = "acacia-particles2d")]
mod ui_particles;
mod ui_sort_interleaving;

/// The mixed app of the camera job tests with UI, its Camera3D looking at
/// z = 0 from z = 111, and the Camera3D.
fn ui_app(gpu: &GpuDevice, camera2d_jobs: bool) -> (App, FrameTarget, Entity) {
    let (mut app, target, camera3d) = composed_mixed_app(
        gpu,
        false,
        &[("acacia-ui-paint", acacia_ui_paint::shader_registry::VARIANT_SETS)],
        camera2d_jobs,
        1,
    );
    look_at_z0_from_z111(&mut app, camera3d);
    acacia_ui_paint::insert_ui_features(&mut app.world, "ldr");
    app.add_resource(acacia_text::GlyphAtlas::new());
    app.add_resource(UIGpuBuffers::new());
    if app
        .world
        .get_resource::<acacia_render::RenderOutputPreparers>()
        .is_none()
    {
        app.add_resource(acacia_render::RenderOutputPreparers::default());
    }
    app.world
        .resource_mut::<acacia_render::RenderOutputPreparers>()
        .register(
            &[
                "acacia::ui_world_space",
                "acacia::ui_screen_camera",
                "acacia::ui_overlay",
            ],
            acacia_ui_paint::ui_gpu_upload_system,
        );
    (app, target, camera3d)
}

/// Where a canvas is drawn.
enum Canvas {
    Overlay,
    /// In the world, centered on a 2D node.
    World(Entity),
    /// Into `rect` of the target, by the camera it names.
    Camera(Entity, [i32; 4]),
}

/// Make `canvas`, laid out at `layout_size`, the frame's only canvas, with a
/// green rect at `position` of `size` in its layout. A world canvas is one
/// world unit to a layout pixel.
fn show(app: &mut App, canvas: Canvas, layout_size: [f32; 2], position: [f32; 2], size: [f32; 2]) {
    let mut list = UIDrawList::new();
    list.rect_instances
        .push(UIRectInstance::solid(position, size, [0.0, 1.0, 0.0, 1.0]));
    list.batches.push(UIBatch {
        kind: BatchKind::Rect,
        instance_start: 0,
        instance_count: 1,
        clip: ClipId::ROOT,
        image_source: None,
        image_sampler: Default::default(),
        transform: None,
        view_slot: 0,
    });
    let mut entry = UICanvasDrawEntry {
        entity: acacia_core::Entity::new(500, 1),
        target_window: acacia_window::PRIMARY_WINDOW_ID,
        sort_layer: SortLayer::new(1),
        sort_order: SortOrder::new(0),
        target_camera: None,
        world_placement: None,
        view_index: 0,
        view_count: 1,
        layout_size,
        screen_rect: None,
        pixels_per_unit: 1.0,
        world_size: [0.0; 2],
        depth_test: false,
        face_camera: false,
        batch_start: 0,
        batch_count: 1,
    };
    let (mut overlay, mut world, mut camera) = (Vec::new(), Vec::new(), Vec::new());
    match canvas {
        Canvas::Overlay => overlay.push(entry),
        Canvas::World(node) => {
            entry.world_placement = Some(node);
            entry.world_size = layout_size;
            world.push(entry);
        }
        Canvas::Camera(target, rect) => {
            entry.target_camera = Some(target);
            entry.screen_rect = Some(rect);
            camera.push(entry);
        }
    }
    app.world.insert_resource(list);
    app.world.insert_resource(UIOverlayDrawList { entries: overlay });
    app.world.insert_resource(UIWorldSpaceDrawList { entries: world });
    app.world.insert_resource(UIScreenCameraDrawList { entries: camera });
}

#[test]
fn ui_canvases_draw_in_the_jobs_of_the_cameras_that_show_them() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, target, camera3d) = ui_app(&gpu, true);
    let mut failures = Vec::new();
    let mut check = |app: &mut App, case: &str, xs: [u32; 2], want: [Pixel; 2]| {
        let pixels = render(app, &target, &gpu);
        let got = xs.map(|x| pixel(&pixels, x));
        if !want.iter().zip(got).all(|(want, got)| want.matches(got)) {
            failures.push(format!("{case}: got {got:?} at x {xs:?}, want {want:?}"));
        }
    };

    // A 32x32 canvas on a 2D node at the origin covers world [-16, 16], which
    // the Camera3D shows at x [24, 40].
    let node = app.world.spawn();
    app.world.add_component(node, WorldTransform2D::default());
    show(&mut app, Canvas::World(node), [32.0; 2], [0.0; 2], [32.0; 2]);
    check(
        &mut app,
        "a world canvas on a 2D node under the Camera3D",
        [16, 32],
        [Pixel::Reddish, Pixel::Greenish],
    );

    // A Camera2D clearing all of the view sees world [-32, 32], so it shows the
    // canvas at x [16, 48] over its own clear.
    let camera2d = app.world.spawn();
    app.world.add_component(
        camera2d,
        Camera2D::default()
            .with_priority(1)
            .with_viewport(CameraViewport::FULL)
            .expect("valid viewport")
            .with_clear_mode(CameraClearMode::SolidColor)
            .with_clear_color(TEAL),
    );
    app.world.add_component(camera2d, WorldTransform2D::default());
    check(
        &mut app,
        "a world canvas on a 2D node under a SolidColor Camera2D",
        [8, 20],
        [TEAL_PIXEL, Pixel::Greenish],
    );

    show(&mut app, Canvas::Overlay, [64.0; 2], [16.0; 2], [32.0; 2]);
    check(
        &mut app,
        "an overlay canvas over a SolidColor Camera2D",
        [8, 32],
        [TEAL_PIXEL, Pixel::Greenish],
    );

    // On the right half the Camera2D clears only its own viewport, after the
    // Camera3D. A camera canvas drawn in the wrong job would be cleared or
    // never drawn.
    app.world
        .get_component_mut::<Camera2D>(camera2d)
        .unwrap()
        .set_viewport(CameraViewport {
            x: 0.5,
            y: 0.0,
            width: 0.5,
            height: 1.0,
        })
        .expect("valid viewport");
    show(
        &mut app,
        Canvas::Camera(camera2d, [32, 0, 32, 64]),
        [32.0, 64.0],
        [8.0, 16.0],
        [16.0, 32.0],
    );
    check(
        &mut app,
        "a camera canvas on the Camera2D",
        [36, 48],
        [TEAL_PIXEL, Pixel::Greenish],
    );
    show(
        &mut app,
        Canvas::Camera(camera3d, [0, 0, 32, 64]),
        [32.0, 64.0],
        [8.0, 16.0],
        [16.0, 32.0],
    );
    check(
        &mut app,
        "a camera canvas on the Camera3D",
        [4, 16],
        [Pixel::Reddish, Pixel::Greenish],
    );
    assert!(failures.is_empty(), "{}", failures.join("; "));
}

/// A world canvas draws only for the cameras that see its layer, as a mesh
/// or a sprite does.
#[test]
fn a_world_canvas_draws_only_for_the_cameras_that_see_its_layer() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, target, camera3d) = ui_app(&gpu, true);
    let mut failures = Vec::new();
    let mut check = |app: &mut App, case: &str, want: Pixel| {
        let pixels = render(app, &target, &gpu);
        let got = pixel(&pixels, 32);
        if !want.matches(got) {
            failures.push(format!("{case}: got {got:?}, want {want:?}"));
        }
    };

    // The canvas of the first test, at x [24, 40] under the Camera3D and
    // [16, 48] under a full Camera2D, on layer 3 alone.
    let node = app.world.spawn();
    app.world.add_component(node, WorldTransform2D::default());
    show(&mut app, Canvas::World(node), [32.0; 2], [0.0; 2], [32.0; 2]);
    app.world.register_component::<RenderLayers>("RenderLayers");
    let canvas = app.world.spawn();
    app.world.add_component(canvas, RenderLayers(1 << 3));
    app.world.resource_mut::<UIWorldSpaceDrawList>().entries[0].entity = canvas;

    check(&mut app, "a Camera3D seeing every layer", Pixel::Greenish);
    app.world
        .get_component_mut::<Camera3D>(camera3d)
        .unwrap()
        .set_culling_mask(acacia_app::RenderLayerMask::new(RenderLayers::DEFAULT.0));
    check(&mut app, "a Camera3D seeing the default layer alone", Pixel::Reddish);

    let camera2d = app.world.spawn();
    app.world.add_component(
        camera2d,
        Camera2D::default()
            .with_priority(1)
            .with_viewport(CameraViewport::FULL)
            .expect("valid viewport")
            .with_clear_mode(CameraClearMode::SolidColor)
            .with_clear_color(TEAL)
            .with_culling_mask(acacia_app::RenderLayerMask::new(RenderLayers::DEFAULT.0)),
    );
    app.world.add_component(camera2d, WorldTransform2D::default());
    check(&mut app, "a Camera2D seeing the default layer alone", TEAL_PIXEL);
    app.world
        .get_component_mut::<Camera2D>(camera2d)
        .unwrap()
        .set_culling_mask(acacia_app::RenderLayerMask::new(1 << 3));
    check(&mut app, "a Camera2D seeing layer 3", Pixel::Greenish);
    assert!(failures.is_empty(), "{}", failures.join("; "));
}

/// A world canvas a Camera2D on the right half of the window shows draws
/// where that camera shows its world, in the camera's viewport.
#[test]
fn a_world_canvas_draws_in_the_viewport_of_a_camera2d() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, target, camera3d) = ui_app(&gpu, true);
    // A 16x16 canvas at the origin, on layer 3, which only the Camera2D sees.
    let node = app.world.spawn();
    app.world.add_component(node, WorldTransform2D::default());
    show(&mut app, Canvas::World(node), [16.0; 2], [0.0; 2], [16.0; 2]);
    app.world.register_component::<RenderLayers>("RenderLayers");
    let canvas = app.world.spawn();
    app.world.add_component(canvas, RenderLayers(1 << 3));
    app.world.resource_mut::<UIWorldSpaceDrawList>().entries[0].entity = canvas;
    app.world
        .get_component_mut::<Camera3D>(camera3d)
        .unwrap()
        .set_culling_mask(acacia_app::RenderLayerMask::new(RenderLayers::DEFAULT.0));
    let camera2d = app.world.spawn();
    app.world.add_component(
        camera2d,
        Camera2D::default()
            .with_priority(1)
            .with_viewport(CameraViewport {
                x: 0.5,
                y: 0.0,
                width: 0.5,
                height: 1.0,
            })
            .expect("valid viewport")
            .with_clear_mode(CameraClearMode::SolidColor)
            .with_clear_color(TEAL),
    );
    app.world.add_component(camera2d, WorldTransform2D::default());

    // The Camera2D shows world [-16, 16] across its 32 pixels, so the canvas
    // covers x [40, 56], the middle of the right half.
    let pixels = render(&mut app, &target, &gpu);
    let got = [28, 36, 48].map(|x| pixel(&pixels, x));
    let want = [Pixel::Reddish, TEAL_PIXEL, Pixel::Greenish];
    assert!(
        want.iter().zip(got).all(|(want, got)| want.matches(got)),
        "got {got:?} at x [28, 36, 48], want {want:?}"
    );
}

/// A world canvas draws in the middle of each half of a split screen whose
/// Camera3Ds both look at it.
#[test]
fn a_world_canvas_draws_in_each_half_of_a_split_screen() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, target, left) = ui_app(&gpu, true);
    let half = |x| CameraViewport {
        x,
        width: 0.5,
        ..CameraViewport::FULL
    };
    let camera = app.world.get_component::<Camera3D>(left).unwrap().clone();
    let transform = *app.world.get_component::<WorldTransform3D>(left).unwrap();
    app.world
        .get_component_mut::<Camera3D>(left)
        .unwrap()
        .set_viewport(half(0.0))
        .expect("valid viewport");
    let right = app.world.spawn();
    app.world.add_component(
        right,
        camera
            .with_priority(1)
            .with_viewport(half(0.5))
            .expect("valid viewport"),
    );
    app.world.add_component(right, transform);
    // The 32x32 canvas of the first test, 16 pixels wide in each half.
    let node = app.world.spawn();
    app.world.add_component(node, WorldTransform2D::default());
    show(&mut app, Canvas::World(node), [32.0; 2], [0.0; 2], [32.0; 2]);

    let pixels = render(&mut app, &target, &gpu);
    let xs = [4, 10, 16, 22, 36, 42, 48, 54];
    let got = xs.map(|x| pixel(&pixels, x));
    let want = [
        Pixel::Reddish,
        Pixel::Greenish,
        Pixel::Greenish,
        Pixel::Greenish,
        Pixel::Reddish,
        Pixel::Greenish,
        Pixel::Greenish,
        Pixel::Greenish,
    ];
    assert!(
        want.iter().zip(got).all(|(want, got)| want.matches(got)),
        "got {got:?} at x {xs:?}, want {want:?}"
    );
}

#[test]
fn the_screen_overlay_draws_under_the_immediate_overlay() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, target, _) = ui_app(&gpu, true);
    show(&mut app, Canvas::Overlay, [64.0; 2], [0.0; 2], [64.0; 2]);
    // The Camera3D shows world x [-64, 0] at z = 0 on the left half.
    let [a, b, c, d] =
        [[-64.0, -64.0], [0.0, -64.0], [0.0, 64.0], [-64.0, 64.0]].map(|[x, y]| glam::Vec3::new(x, y, 0.0));
    let blue = Color::new(0.0, 0.0, 1.0, 1.0);
    {
        let mut gizmos = app.world.resource_mut::<Gizmos3D>();
        let mut overlay = gizmos.with_depth_mode(GizmoDepthMode::Overlay);
        overlay.triangle(a.to_script(), b.to_script(), c.to_script(), blue);
        overlay.triangle(a.to_script(), c.to_script(), d.to_script(), blue);
    }
    let pixels = render(&mut app, &target, &gpu);
    let got = [16, 48].map(|x| pixel(&pixels, x));
    assert!(
        Pixel::Bluish.matches(got[0]) && Pixel::Greenish.matches(got[1]),
        "got {got:?}, want the immediate overlay on the left over the green overlay canvas"
    );
}

#[test]
fn the_screen_overlay_covers_each_half_of_a_split_screen() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, target, left) = ui_app(&gpu, true);
    let half = |x| CameraViewport {
        x,
        width: 0.5,
        ..CameraViewport::FULL
    };
    let camera = app.world.get_component::<Camera3D>(left).unwrap().clone();
    app.world
        .get_component_mut::<Camera3D>(left)
        .unwrap()
        .set_viewport(half(0.0))
        .expect("valid viewport");
    let right = app.world.spawn();
    app.world.add_component(
        right,
        camera
            .with_priority(1)
            .with_viewport(half(0.5))
            .expect("valid viewport"),
    );
    app.world.add_component(right, WorldTransform3D::default());
    show(&mut app, Canvas::Overlay, [64.0; 2], [0.0; 2], [64.0; 2]);

    let pixels = render(&mut app, &target, &gpu);

    let got = [16, 48].map(|x| pixel(&pixels, x));
    assert!(
        got.iter().all(|&got| Pixel::Greenish.matches(got)),
        "got {got:?}, want the green overlay canvas over both halves"
    );
}

#[test]
fn a_world_canvas_stays_in_a_camera2ds_viewport_when_that_camera_renders_first() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, target, camera3d) = ui_app(&gpu, true);
    let node = app.world.spawn();
    app.world.add_component(node, WorldTransform2D::default());
    show(&mut app, Canvas::World(node), [16.0; 2], [0.0; 2], [16.0; 2]);
    app.world.register_component::<RenderLayers>("RenderLayers");
    let canvas = app.world.spawn();
    app.world.add_component(canvas, RenderLayers(1 << 3));
    app.world.resource_mut::<UIWorldSpaceDrawList>().entries[0].entity = canvas;
    {
        let mut camera = app.world.get_component_mut::<Camera3D>(camera3d).unwrap();
        camera.set_culling_mask(acacia_app::RenderLayerMask::new(RenderLayers::DEFAULT.0));
        camera
            .set_viewport(CameraViewport {
                width: 0.5,
                ..CameraViewport::FULL
            })
            .expect("valid viewport");
    }
    let camera2d = app.world.spawn();
    app.world.add_component(
        camera2d,
        Camera2D::default()
            .with_priority(-1)
            .with_viewport(CameraViewport {
                x: 0.5,
                y: 0.0,
                width: 0.5,
                height: 1.0,
            })
            .expect("valid viewport")
            .with_clear_mode(CameraClearMode::SolidColor)
            .with_clear_color(TEAL),
    );
    app.world.add_component(camera2d, WorldTransform2D::default());
    let pixels = render(&mut app, &target, &gpu);
    for x in [44, 52] {
        let got = pixel(&pixels, x);
        assert!(
            Pixel::Greenish.matches(got),
            "at x {x}, got {got:?}, want the canvas green"
        );
    }
    for x in [36, 60] {
        let got = pixel(&pixels, x);
        let want = [0u8, 128, 255, 255];
        assert!(
            got.iter().zip(want).all(|(got, want)| got.abs_diff(want) <= 1),
            "at x {x}, got {got:?}, want the camera background {want:?}"
        );
    }
}

#[test]
fn a_camera2d_chain_created_after_ui_gets_its_world_canvas() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, target, camera3d) = ui_app(&gpu, false);
    app.add_plugin(acacia_render2d::InterleavedCamera2DPlugin);
    app.world
        .get_component_mut::<Camera3D>(camera3d)
        .unwrap()
        .set_culling_mask(acacia_app::RenderLayerMask::new(0));
    let camera2d = app.world.spawn();
    app.world.add_component(
        camera2d,
        Camera2D::default()
            .with_priority(1)
            .with_clear_mode(CameraClearMode::SolidColor)
            .with_clear_color(TEAL),
    );
    app.world.add_component(camera2d, WorldTransform2D::default());
    let node = app.world.spawn();
    app.world.add_component(node, WorldTransform2D::default());
    show(&mut app, Canvas::World(node), [16.0; 2], [0.0; 2], [16.0; 2]);
    let pixels = render(&mut app, &target, &gpu);
    let got = pixel(&pixels, 32);
    assert!(
        Pixel::Greenish.matches(got),
        "got {got:?}, want the late chain's canvas green"
    );
    let got = pixel(&pixels, 16);
    assert!(
        TEAL_PIXEL.matches(got),
        "got {got:?}, want its background outside the canvas"
    );
}

#[test]
fn the_screen_overlay_and_the_post_scene_under_it_are_shown_through_the_color_vision_filter_once() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, target, _) = ui_app(&gpu, false);
    // The green canvas covers the left half; the Camera3D clears the right.
    show(&mut app, Canvas::Overlay, [64.0; 2], [0.0; 2], [32.0, 64.0]);
    let pixels = render(&mut app, &target, &gpu);
    let drawn = [16, 48].map(|x| pixel(&pixels, x));
    assert!(Pixel::Greenish.matches(drawn[0]), "got {drawn:?}");

    simulate_deuteranopia(&mut app.world);
    let pixels = render(&mut app, &target, &gpu);

    for (x, drawn) in [16, 48].into_iter().zip(drawn) {
        let want = shown(drawn, Some(&DEUTERANOPIA), 1.0);
        let got = pixel(&pixels, x);
        assert!(
            got.iter().zip(want).all(|(got, want)| got.abs_diff(want) <= 1),
            "x {x}: got {got:?}, want {want:?} from {drawn:?}"
        );
    }
}

/// ScreenSpaceCamera UI on a PixelPerfectViewport Camera2D whose pipeline draws
/// into `"ldr"` before composite (post chain) must land inside the camera's
/// framed output rectangle in pillarbox, letterbox, and smooth-camera overscan
/// modes instead of shifting or clipping against the smaller virtual target.
#[test]
fn screen_space_camera_ui_on_pixel_perfect_camera_with_post_chain_fills_framed_area() {
    use acacia_app::FrameExecution;
    use acacia_gpu::TextureStore;
    use acacia_render::engine::RhiRenderGraph;
    use acacia_render::{
        AcaciaRenderer, FRAME_TARGET_GRAPH_OUTPUT, FrameTargetDescriptor, RenderCorePlugin, RenderOutputPreparers,
        ScreenSize,
    };
    use acacia_render2d::{
        Camera2DJobsPlugin, PixelFramingMode, PixelScalingMode, PixelUpscaleFilter, PixelsPerUnit, RenderPlugin2D,
        SpritePlugin,
    };
    use acacia_shader::ShaderVariantCache;
    use acacia_shader_aot::build_shader_library;
    use acacia_shader_test_support::shader_backend;
    use glam::Vec2;
    use std::sync::Arc;

    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let shaders = Arc::new(
        build_shader_library(
            &[
                ("acacia-render", acacia_render::shader_registry::VARIANT_SETS),
                ("acacia-post", acacia_post::shader_registry::SHARED_VARIANT_SETS),
                ("acacia-ui-paint", acacia_ui_paint::shader_registry::VARIANT_SETS),
                (
                    "acacia-render2d",
                    acacia_render2d::pipeline::shader_variants::RENDER2D_SHADER_VARIANTS,
                ),
            ],
            &[shader_backend(&gpu)],
        )
        .expect("build 2D+post+UI shader library"),
    );

    let run_case = |win_w: u32, win_h: u32, active_rect: [i32; 4], smooth_camera: bool| -> Vec<u8> {
        let mut app = App::new();
        app.add_plugins(acacia_app::MinimalPlugins);
        app.add_resource(ShaderVariantCache::new(Arc::clone(&shaders)));
        acacia_gpu::GpuPlugin::insert_device(&mut app, gpu.clone());
        app.add_plugin(RenderCorePlugin);
        app.add_resource(ScreenSize::new(win_w, win_h));
        app.add_resource(PixelsPerUnit::new(1.0));
        app.add_resource(RhiRenderGraph::new(win_w, win_h));

        let mut pipeline = AcaciaRenderer::new();
        pipeline.add_feature(Box::new(acacia_post::AcaciaTonemapFeature::new()));
        pipeline.add_feature(Box::new(acacia_post::AcaciaCompositeFeature));
        app.add_resource(pipeline);
        app.add_plugin(SpritePlugin);
        app.add_plugin(RenderPlugin2D);
        app.add_plugin(Camera2DJobsPlugin);
        acacia_post::install_fullscreen_pipelines(&mut app.world);
        acacia_ui_paint::insert_ui_features(&mut app.world, FRAME_TARGET_GRAPH_OUTPUT);
        app.add_resource(acacia_text::GlyphAtlas::new());
        app.add_resource(UIGpuBuffers::new());
        if app.world.get_resource::<RenderOutputPreparers>().is_none() {
            app.add_resource(RenderOutputPreparers::default());
        }
        app.world.resource_mut::<RenderOutputPreparers>().register(
            &[
                "acacia::ui_world_space",
                "acacia::ui_screen_camera",
                "acacia::ui_overlay",
            ],
            acacia_ui_paint::ui_gpu_upload_system,
        );
        app.schedule
            .add_exclusive_system(acacia_ecs::Phase::Render, acacia_render::render_pipeline_system);
        acacia_render::config::assemble_default_renderers(&mut app.world).unwrap();

        let target = FrameTargetDescriptor::game_view(win_w, win_h)
            .with_debug_readback()
            .create(&gpu, &mut app.world.resource_mut::<TextureStore>());
        app.add_resource(target.clone());

        let cam = app.world.spawn();
        app.world.add_component(
            cam,
            Camera2D::default()
                .with_scaling_mode(PixelScalingMode::PixelPerfectViewport)
                .with_reference_resolution(Vector2Int::new(32, 32))
                .expect("valid reference resolution")
                .with_framing_mode(PixelFramingMode::Letterbox)
                .with_upscale_filter(Some(PixelUpscaleFilter::Nearest))
                .with_smooth_camera(smooth_camera)
                .with_clear_mode(CameraClearMode::SolidColor)
                .with_clear_color(acacia_core::Color::BLACK),
        );
        let cam_pos = if smooth_camera {
            Vec2::new(0.5, 0.25)
        } else {
            Vec2::ZERO
        };
        app.world.add_component(
            cam,
            acacia_ecs::Transform2D::identity()
                .with_local_position(cam_pos.to_script())
                .to_world(),
        );

        // Fill the camera's active view with a blue sprite so black letterbox
        // bars, the blue framed area, and the inset green ScreenSpaceCamera UI
        // are all distinct.
        let bg_atlas = super::render2d_frame::atlas(&mut app, &gpu, [0, 128, 255, 255]);
        let bg_sprite = acacia_shader_test_support::loaded(acacia_render2d::engine::sprite_from_atlas(
            bg_atlas,
            acacia_core::Rect::from_min_max(Vector2::ZERO, Vector2::splat(64.0)),
            Vec2::splat(0.5),
            1.0,
        ));
        let bg_entity = app.world.spawn();
        app.world.add_component(
            bg_entity,
            acacia_render2d::engine::sprite_renderer_from_handle(bg_sprite),
        );
        app.world.add_component(bg_entity, WorldTransform2D::default());

        // Layout is 32x32 virtual units; inset green rect [4..28, 4..28] leaves
        // a 4-unit (8 physical pixel at 2x scale) teal margin inside the active
        // camera frame and black bars outside it.
        show(
            &mut app,
            Canvas::Camera(cam, active_rect),
            [32.0, 32.0],
            [4.0, 4.0],
            [24.0, 24.0],
        );

        app.run_frame(FrameExecution::UpdateAndRender);
        target.render_result().expect("2D+post+UI frame succeeds");
        let texture = app
            .world
            .resource::<TextureStore>()
            .texture(target.texture)
            .expect("target texture")
            .clone();
        pollster::block_on(acacia_gpu::read_texture_rgba8(&gpu, &texture, win_w, win_h))
    };

    let sample = |pixels: &[u8], width: u32, x: u32, y: u32| -> [u8; 4] {
        let idx = ((y * width + x) * 4) as usize;
        pixels[idx..idx + 4].try_into().unwrap()
    };
    let is_black = |px: [u8; 4]| px[0] <= 2 && px[1] <= 2 && px[2] <= 2 && px[3] >= 253;
    let is_teal = |px: [u8; 4]| px[0] <= 20 && px[1] >= 100 && px[2] >= 180;
    let is_green = |px: [u8; 4]| px[0] <= 20 && px[1] >= 200 && px[2] <= 20;

    // 1. Pillarbox: 128x64 window, active rect [32, 0, 64, 64] on 32x32 ldr.
    let pillar = run_case(128, 64, [32, 0, 64, 64], false);
    assert!(
        is_black(sample(&pillar, 128, 16, 32)) && is_black(sample(&pillar, 128, 112, 32)),
        "pillarbox bars must stay black, got left={:?} right={:?}",
        sample(&pillar, 128, 16, 32),
        sample(&pillar, 128, 112, 32)
    );
    assert!(
        is_teal(sample(&pillar, 128, 35, 32)) && is_teal(sample(&pillar, 128, 92, 32)),
        "pillarbox framed margin must show teal camera clear, got left={:?} right={:?}",
        sample(&pillar, 128, 35, 32),
        sample(&pillar, 128, 92, 32)
    );
    assert!(
        is_green(sample(&pillar, 128, 44, 32))
            && is_green(sample(&pillar, 128, 64, 32))
            && is_green(sample(&pillar, 128, 84, 32)),
        "pillarbox ScreenSpaceCamera UI must fill [40..88, 8..56], got {:?}",
        [
            sample(&pillar, 128, 44, 32),
            sample(&pillar, 128, 64, 32),
            sample(&pillar, 128, 84, 32),
        ]
    );

    // 2. Letterbox (and smooth_camera overscan): 64x128 window, active rect [0, 32, 64, 64].
    for smooth in [false, true] {
        let letter = run_case(64, 128, [0, 32, 64, 64], smooth);
        assert!(
            is_black(sample(&letter, 64, 32, 16)) && is_black(sample(&letter, 64, 32, 112)),
            "letterbox (smooth={smooth}) bars must stay black, got top={:?} bottom={:?}",
            sample(&letter, 64, 32, 16),
            sample(&letter, 64, 32, 112)
        );
        assert!(
            is_teal(sample(&letter, 64, 32, 35)) && is_teal(sample(&letter, 64, 32, 92)),
            "letterbox (smooth={smooth}) framed margin must show teal camera clear, got top={:?} bottom={:?}",
            sample(&letter, 64, 32, 35),
            sample(&letter, 64, 32, 92)
        );
        assert!(
            is_green(sample(&letter, 64, 32, 44))
                && is_green(sample(&letter, 64, 32, 64))
                && is_green(sample(&letter, 64, 32, 84)),
            "letterbox (smooth={smooth}) ScreenSpaceCamera UI must fill [8..56, 40..88], got {:?}",
            [
                sample(&letter, 64, 32, 44),
                sample(&letter, 64, 32, 64),
                sample(&letter, 64, 32, 84),
            ]
        );
    }
}
