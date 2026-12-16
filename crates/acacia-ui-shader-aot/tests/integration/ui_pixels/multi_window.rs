use acacia_core::Entity;
use acacia_ecs::World;
use acacia_render::feature::AcaciaRenderFeature;
use acacia_render::graph::RenderGraph;
use acacia_render::{CameraSourceKind, CurrentRenderCamera, RenderTargetSettings, ScreenSize};
use acacia_rhi::TextureFormat;
use acacia_shader::ShaderVariantCache;
use acacia_ui_paint::batch::{BatchKind, UIBatch, UICanvasDrawEntry, UIOverlayDrawList, UIScreenCameraDrawList};
use acacia_ui_paint::clip::ClipId;
use acacia_ui_paint::feature::{AcaciaUIOverlayFeature, AcaciaUIScreenCameraFeature};
use acacia_ui_paint::{UIColorMatrix, UIDrawList, UIEffect, UIGpuBuffers, UILayerId, UIRectInstance};
use acacia_window::{CurrentRenderWindow, PRIMARY_WINDOW_ID, WindowId, WindowState, Windows};

use super::{SIZE, modes, render_prepared, shaders};

const SECOND_WINDOW: WindowId = WindowId(7);

fn base_entry(
    id: u32,
    window: WindowId,
    layout_size: [f32; 2],
    batch_start: usize,
    batch_count: usize,
    view_index: u32,
) -> UICanvasDrawEntry {
    UICanvasDrawEntry {
        entity: Entity::new(id, 1),
        target_window: window,
        sort_layer: 1,
        sort_order: 0,
        target_camera: None,
        world_placement: None,
        view_index,
        view_count: 1,
        layout_size,
        screen_rect: None,
        pixels_per_unit: 1.0,
        world_size: [0.0; 2],
        depth_test: false,
        face_camera: false,
        batch_start,
        batch_count,
    }
}

fn push_solid_rect(list: &mut UIDrawList, origin: [f32; 2], size: [f32; 2], color: [f32; 4]) -> usize {
    let instance_start = list.rect_instances.len() as u32;
    list.rect_instances.push(UIRectInstance::solid(origin, size, color));
    let batch_index = list.batches.len();
    list.batches.push(UIBatch {
        kind: BatchKind::Rect,
        instance_start,
        instance_count: 1,
        clip: ClipId::ROOT,
        image_source: None,
        image_sampler: Default::default(),
        transform: None,
        view_slot: 0,
    });
    batch_index
}

fn at(pixels: &[u8], width: u32, [x, y]: [u32; 2]) -> [u8; 4] {
    let start = ((y * width + x) * 4) as usize;
    pixels[start..start + 4].try_into().unwrap()
}

fn multi_window_world(gpu: &acacia_gpu::GpuDevice, format: TextureFormat) -> World {
    let mut world = World::new();
    world.insert_resource(gpu.clone());
    world.insert_resource(ShaderVariantCache::new(shaders(gpu)));
    world.insert_resource(RenderTargetSettings {
        ldr_format: format,
        ..Default::default()
    });
    let mut windows = Windows::from_primary(WindowState {
        id: PRIMARY_WINDOW_ID,
        width: SIZE,
        height: SIZE,
        scale_factor: 1.0,
        ..WindowState::default()
    });
    windows.insert(WindowState {
        id: SECOND_WINDOW,
        width: SIZE * 2,
        height: SIZE,
        scale_factor: 2.0,
        ..WindowState::default()
    });
    world.insert_resource(windows);
    world.insert_resource(ScreenSize {
        width: SIZE,
        height: SIZE,
    });
    world.insert_resource(acacia_ui_text::GlyphAtlas::new());
    world.insert_resource(UIGpuBuffers::new());
    world
}

#[test]
fn secondary_window_renders_its_own_overlay_canvas_at_its_own_scale_and_excludes_primary() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let format = TextureFormat::Rgba8UnormSrgb;
    let mut world = multi_window_world(&gpu, format);

    let mut list = UIDrawList::new();
    // Canvas 0 (primary): full opaque red box.
    push_solid_rect(&mut list, [0.0, 0.0], [64.0, 64.0], [1.0, 0.0, 0.0, 1.0]);
    let primary_entry = base_entry(1, PRIMARY_WINDOW_ID, [64.0, 64.0], 0, 1, 0);

    // Canvas 1 (secondary, 128x64 @ 2x => 64x32 logical): full green box + isolated blue child layer.
    push_solid_rect(&mut list, [0.0, 0.0], [64.0, 32.0], [0.0, 1.0, 0.0, 1.0]);
    let layer = list.layers.open(UILayerId::ROOT, 2, 0.0);
    list.layers
        .set_chain(layer, vec![UIEffect::ColorMatrix(UIColorMatrix::opacity(0.8))]);
    push_solid_rect(&mut list, [16.0, 8.0], [32.0, 16.0], [0.0, 0.0, 1.0, 1.0]);
    list.layers.grow(layer, [16.0, 8.0, 32.0, 16.0]);
    list.layers.close(layer, 3);
    let secondary_entry = base_entry(2, SECOND_WINDOW, [64.0, 32.0], 1, 2, 1);

    world.insert_resource(UIOverlayDrawList {
        entries: vec![primary_entry, secondary_entry],
    });
    world.insert_resource(list);

    // Execute secondary window at 128x64: must draw green + 2x scaled blue layer, zero red bleed.
    world.insert_resource(CurrentRenderWindow(SECOND_WINDOW));
    world.insert_resource(ScreenSize {
        width: SIZE * 2,
        height: SIZE,
    });
    acacia_ui_paint::ui_gpu_upload_system(&mut world);
    let secondary_pixels = render_prepared(
        &gpu,
        &world,
        &AcaciaUIOverlayFeature,
        format,
        modes::CanvasMode::Overlay,
        [SIZE * 2, SIZE],
    );

    // Logical [16..48, 8..24] at 2x physical scale lands at pixels [32..96, 16..48].
    let inside_blue = at(&secondary_pixels, SIZE * 2, [64, 32]);
    let border_green = at(&secondary_pixels, SIZE * 2, [10, 10]);
    let right_half_green = at(&secondary_pixels, SIZE * 2, [110, 32]);
    assert!(
        border_green[1] > 230 && border_green[0] < 10 && border_green[2] < 10,
        "border={border_green:?}, blue={inside_blue:?}, right={right_half_green:?}"
    );
    assert!(
        inside_blue[2] > 180 && inside_blue[1] < 130 && inside_blue[0] < 10,
        "blue={inside_blue:?}, border={border_green:?}"
    );
    assert!(
        right_half_green[1] > 230 && right_half_green[0] < 10 && right_half_green[2] < 10,
        "{right_half_green:?}"
    );

    // Execute primary window at 64x64: must draw red only, zero green/blue bleed from secondary.
    world.insert_resource(CurrentRenderWindow(PRIMARY_WINDOW_ID));
    world.insert_resource(ScreenSize {
        width: SIZE,
        height: SIZE,
    });
    acacia_ui_paint::ui_gpu_upload_system(&mut world);
    let primary_pixels = render_prepared(
        &gpu,
        &world,
        &AcaciaUIOverlayFeature,
        format,
        modes::CanvasMode::Overlay,
        [SIZE, SIZE],
    );
    let center_red = at(&primary_pixels, SIZE, [32, 32]);
    assert!(
        center_red[0] > 230 && center_red[1] < 10 && center_red[2] < 10,
        "{center_red:?}"
    );
}

#[test]
fn secondary_window_renders_its_own_screen_camera_canvas_without_primary_bleed() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let format = TextureFormat::Rgba8UnormSrgb;
    let mut world = multi_window_world(&gpu, format);
    let camera = Entity::new(100, 1);

    let mut list = UIDrawList::new();
    push_solid_rect(&mut list, [0.0, 0.0], [64.0, 64.0], [1.0, 0.0, 0.0, 1.0]);
    push_solid_rect(&mut list, [0.0, 0.0], [32.0, 32.0], [0.0, 0.0, 1.0, 1.0]);

    let primary_entry = UICanvasDrawEntry {
        target_camera: Some(camera),
        screen_rect: Some([0, 0, 64, 64]),
        depth_test: true,
        ..base_entry(1, PRIMARY_WINDOW_ID, [64.0, 64.0], 0, 1, 0)
    };
    let secondary_entry = UICanvasDrawEntry {
        target_camera: Some(camera),
        screen_rect: Some([16, 16, 32, 32]),
        depth_test: true,
        ..base_entry(2, SECOND_WINDOW, [32.0, 32.0], 1, 1, 1)
    };

    world.insert_resource(CurrentRenderCamera {
        entity: Some(camera),
        is_main: true,
        target_texture: None,
        kind: Some(CameraSourceKind::Camera3D),
        culling_mask: u32::MAX,
    });
    world.insert_resource(UIScreenCameraDrawList {
        entries: vec![primary_entry, secondary_entry],
    });
    world.insert_resource(list);

    world.insert_resource(CurrentRenderWindow(SECOND_WINDOW));
    world.insert_resource(ScreenSize {
        width: SIZE,
        height: SIZE,
    });
    acacia_ui_paint::ui_gpu_upload_system(&mut world);

    // Graph for secondary window emits only 1 ui_screen_camera pass (not primary's pass).
    let mut inspect_graph = RenderGraph::new(SIZE, SIZE);
    inspect_graph.add_pass("scene", |pass| {
        pass.write_color("ldr", format);
        pass.write_depth("depth", acacia_render::RenderTargetSettings::default().depth_format);
    });
    AcaciaUIScreenCameraFeature.build(&mut inspect_graph, &world);
    let cam_passes = acacia_render::debug::pass_names(&inspect_graph)
        .into_iter()
        .filter(|&name| name == "ui_screen_camera")
        .count();
    assert_eq!(cam_passes, 1);

    let pixels = render_prepared(
        &gpu,
        &world,
        &AcaciaUIScreenCameraFeature,
        format,
        modes::CanvasMode::Camera {
            screen_rect: Some([16, 16, 32, 32]),
        },
        [SIZE, SIZE],
    );
    let inside = at(&pixels, SIZE, [32, 32]);
    let outside = at(&pixels, SIZE, [4, 4]);
    assert!(inside[2] > 230 && inside[0] < 10 && inside[1] < 10, "{inside:?}");
    assert_eq!(
        outside,
        [0, 0, 0, 255],
        "primary canvas red must not appear: {outside:?}"
    );
}
