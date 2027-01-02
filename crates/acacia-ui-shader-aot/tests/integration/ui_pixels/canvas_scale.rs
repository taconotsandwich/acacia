use acacia_app::{SortLayer, SortOrder};
use acacia_core::Vector2;
use acacia_ecs::World;
use acacia_gpu::GpuDevice;
use acacia_loader::{AssetEvent, Handle};
use acacia_rhi::TextureFormat;
use acacia_ui_mount::canvas::{CanvasScaleMode, CanvasScreenMatchMode, RenderMode, UICanvas};
use acacia_ui_mount::engine::UICanvasDocumentHandle;
use acacia_ui_paint::batch::{BatchKind, UIBatch, UIOverlayDrawList, UIScreenCameraDrawList, UIWorldSpaceDrawList};
use acacia_ui_paint::clip::{ClipId, ClipShape};
use acacia_ui_paint::{UIColorMatrix, UIDrawList, UIEffect, UILayerId, UIRectInstance};
use acacia_window::{PRIMARY_WINDOW_ID, WindowState};
use {acacia_node::NodeAsset, acacia_ui_mount::UIDocumentStore};
use {
    acacia_ui_draw::ui_paint_system, acacia_ui_mount::systems::UIFrameContext,
    acacia_ui_mount::systems::canvas_sync::ui_canvas_sync_system, acacia_ui_mount::systems::layout::ui_layout_system,
    acacia_ui_mount::systems::style::ui_style_resolution_system,
    acacia_ui_mount::systems::text::ui_text_shaping_system, acacia_ui_mount::systems::ui_frame_context_system,
};

use super::{CanvasMode, SIZE, assert_pixel, render_configured, scene};

#[test]
fn production_canvas_scaling_keeps_clips_aligned_with_direct_and_isolated_geometry() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let layout_size = [SIZE as f32 / 1.5; 2];
    for mode in [CanvasMode::Overlay, CanvasMode::Camera { screen_rect: None }] {
        for isolated in [false, true] {
            for shaped in [false, true] {
                eprintln!("canvas clip case: {mode:?}, isolated={isolated}, shaped={shaped}");
                let mut effects = Vec::new();
                // Camera canvases own a surface in the production paint path.
                if matches!(mode, CanvasMode::Camera { .. }) {
                    effects.push(Vec::new());
                }
                if isolated {
                    effects.push(vec![UIEffect::ColorMatrix(UIColorMatrix::opacity(0.5))]);
                }
                let mut list = scene(&effects);
                let viewport = list.clips.push_shape(
                    ClipId::ROOT,
                    ClipShape::Rect([0.0, 0.0, layout_size[0], layout_size[1]]),
                );
                let shape = if shaped {
                    ClipShape::Ellipse {
                        center: [28.0; 2],
                        radii: [8.0; 2],
                    }
                } else {
                    ClipShape::Rect([20.0, 20.0, 16.0, 16.0])
                };
                let clip = list.clips.push_shape(viewport, shape);
                list.batches[0].clip = clip;
                if isolated {
                    let layer = list.layers.resolve_order().next().unwrap();
                    list.layers.set_boundary_clip(layer, clip);
                }
                let pixels = render_configured(&gpu, list, acacia_rhi::TextureFormat::Rgba8Unorm, mode, |world| {
                    if let Some(mut entries) = world.get_resource_mut::<UIOverlayDrawList>() {
                        entries.entries[0].layout_size = layout_size;
                    }
                    if let Some(mut entries) = world.get_resource_mut::<UIScreenCameraDrawList>() {
                        entries.entries[0].layout_size = layout_size;
                    }
                });
                let red = if isolated { 128 } else { 255 };
                // Logical clip [20,36] becomes target [30,54]. Both axes must
                // retain coverage beyond the unscaled clip and canvas extents.
                assert_pixel(&pixels, [51, 42], [red, 0, 0, 255], 2);
                assert_pixel(&pixels, [42, 51], [red, 0, 0, 255], 2);
                assert_pixel(&pixels, [58, 42], [0, 0, 0, 255], 1);
                assert_pixel(&pixels, [42, 58], [0, 0, 0, 255], 1);
                assert_pixel(&pixels, [27, 42], [0, 0, 0, 255], 1);
                assert_pixel(&pixels, [31, 31], [if shaped { 0 } else { red }, 0, 0, 255], 2);
            }
        }
    }
}

/// A red square with its edges between two layout pixels, in as many
/// layers as `effects` names, each one bounded a little wider than the
/// square so the square's edges fall inside the surface rather than on it.
fn half_pixel_square(effects: &[Vec<UIEffect>]) -> UIDrawList {
    let mut list = UIDrawList::new();
    list.rect_instances
        .push(UIRectInstance::solid([8.5, 8.5], [11.0, 11.0], [1.0, 0.0, 0.0, 1.0]));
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
    let mut parent = UILayerId::ROOT;
    let mut layers = Vec::new();
    for effect in effects {
        let layer = list.layers.open(parent, 0, 0.0);
        list.layers.set_chain(layer, effect.clone());
        layers.push(layer);
        parent = layer;
    }
    if parent != UILayerId::ROOT {
        list.layers.grow(parent, [8.0, 8.0, 12.0, 12.0]);
    }
    for layer in layers.into_iter().rev() {
        list.layers.close(layer, 1);
    }
    list
}

/// The square on a window at twice the scale: SIZE pixels across, laid out
/// at half as many layout pixels.
fn render_at_twice_the_scale(gpu: &GpuDevice, list: UIDrawList, mode: CanvasMode) -> Vec<u8> {
    let layout_size = [SIZE as f32 / 2.0; 2];
    render_configured(gpu, list, TextureFormat::Rgba8Unorm, mode, |world| {
        world.insert_resource(WindowState {
            width: SIZE,
            height: SIZE,
            scale_factor: 2.0,
            ..Default::default()
        });
        if let Some(mut entries) = world.get_resource_mut::<UIOverlayDrawList>() {
            entries.entries[0].layout_size = layout_size;
        }
        if let Some(mut entries) = world.get_resource_mut::<UIScreenCameraDrawList>() {
            entries.entries[0].layout_size = layout_size;
        }
    })
}

/// An isolated layer is drawn at the window's pixels, so at twice the scale
/// its surface holds every pixel the window shows of it: an edge between two
/// layout pixels stays as sharp through the surface as it is drawn directly.
#[test]
fn production_isolated_layers_match_direct_drawing_at_twice_the_scale() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let direct = render_at_twice_the_scale(&gpu, half_pixel_square(&[]), CanvasMode::Overlay);
    // Layout [8.5, 19.5] is window [17, 39].
    assert_pixel(&direct, [28, 28], [255, 0, 0, 255], 1);
    assert_pixel(&direct, [4, 4], [0, 0, 0, 255], 1);
    for (mode, effects) in [
        (CanvasMode::Overlay, vec![Vec::new()]),
        (CanvasMode::Overlay, vec![Vec::new(), Vec::new()]),
        // Camera canvases own a surface in the production paint path.
        (CanvasMode::Camera { screen_rect: None }, vec![Vec::new()]),
    ] {
        let isolated = render_at_twice_the_scale(&gpu, half_pixel_square(&effects), mode);
        for (index, (expected, actual)) in direct
            .as_chunks::<4>()
            .0
            .iter()
            .zip(isolated.as_chunks::<4>().0)
            .enumerate()
        {
            // An intermediate RGBA8 surface adds one quantization step at antialiased edges.
            assert!(
                expected
                    .iter()
                    .zip(actual)
                    .all(|(left, right)| left.abs_diff(*right) <= 1),
                "{mode:?} through {} layers: pixel [{}, {}] is {actual:?}, drawn directly {expected:?}",
                effects.len(),
                index % SIZE as usize,
                index / SIZE as usize
            );
        }
    }
}

/// A red 16px square 8px from the corner of a canvas that keeps its physical
/// size, on a window SIZE pixels across at scale 1 on a monitor of
/// `pixels_per_inch`.
fn physical_size_square(gpu: &GpuDevice, pixels_per_inch: Option<f32>) -> Vec<u8> {
    let manifest = acacia_ui_compiler::assemble_authoring_manifest(&[]).unwrap();
    let compiled = acacia_ui_compiler::compile_ui_document(
        "physical-size.html",
        r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#square { position: absolute; left: 8px; top: 8px; width: 16px; height: 16px; background-color: rgb(255, 0, 0); }
</style></head><body><div id="square"></div></body></html>"#,
        &manifest,
    )
    .unwrap();
    let document = Handle::<NodeAsset>::new(acacia_core::AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&document));
    assert!(acacia_loader::engine::handle_set_loaded(&document, compiled));
    let mut world = World::new();
    world.register_event::<AssetEvent>();
    world.register_component::<UICanvas>("UICanvas");
    world.insert_resource(WindowState {
        width: SIZE,
        height: SIZE,
        scale_factor: 1.0,
        pixels_per_inch,
        ..Default::default()
    });
    world.insert_resource(UIFrameContext::default());
    world.insert_resource(UIDocumentStore::new());
    world.insert_resource(acacia_text::FontSystem::new());
    world.insert_resource(acacia_text::GlyphAtlas::new());
    world.insert_resource(UIDrawList::new());
    world.insert_resource(UIOverlayDrawList::new());
    world.insert_resource(UIScreenCameraDrawList::new());
    world.insert_resource(UIWorldSpaceDrawList::new());
    let entity = world.spawn();
    world.add_component(
        entity,
        UICanvas::default()
            .with_document_id_handle(document)
            .with_mode(RenderMode::ScreenSpaceOverlay)
            .with_scale_mode(CanvasScaleMode::ConstantPhysicalSize)
            .with_target_window(PRIMARY_WINDOW_ID)
            .with_sort_layer(SortLayer::new(1))
            .with_sort_order(SortOrder::new(0))
            .with_reference_resolution(Vector2::splat(SIZE as f32))
            .with_screen_match_mode(CanvasScreenMatchMode::MatchWidthOrHeight)
            .with_match_width_or_height(0.5)
            .with_pixels_per_unit(1.0)
            .with_world_size(Vector2::splat(1.0))
            .with_depth_test(false)
            .with_face_camera(false),
    );
    ui_canvas_sync_system(&mut world);
    ui_frame_context_system(&mut world);
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    ui_text_shaping_system(&mut world);
    ui_paint_system(&mut world);
    let list = world.remove_resource::<UIDrawList>().unwrap();
    let entries = world.remove_resource::<UIOverlayDrawList>().unwrap();
    render_configured(gpu, list, TextureFormat::Rgba8Unorm, CanvasMode::Overlay, |world| {
        world.insert_resource(entries)
    })
}

/// A CSS pixel is 1/96 inch, so on a monitor of 192 pixels per inch at
/// scale 1 it covers two window pixels, and a monitor that reports no
/// density keeps one.
#[test]
fn constant_physical_size_draws_css_pixels_at_the_monitor_density() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    // Layout [8, 24] is window [16, 48].
    let dense = physical_size_square(&gpu, Some(192.0));
    assert_pixel(&dense, [12, 12], [0, 0, 0, 255], 1);
    assert_pixel(&dense, [18, 18], [255, 0, 0, 255], 1);
    assert_pixel(&dense, [45, 45], [255, 0, 0, 255], 1);
    assert_pixel(&dense, [51, 51], [0, 0, 0, 255], 1);
    let unknown = physical_size_square(&gpu, None);
    assert_pixel(&unknown, [12, 12], [255, 0, 0, 255], 1);
    assert_pixel(&unknown, [28, 28], [0, 0, 0, 255], 1);
}

fn render_integer_scaled_boxes(gpu: &GpuDevice, scale_factor: f64) -> Vec<u8> {
    let manifest = acacia_ui_compiler::assemble_authoring_manifest(&[]).unwrap();
    let compiled = acacia_ui_compiler::compile_ui_document(
        "integer-scale.html",
        r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#red { position: absolute; left: 4px; top: 4px; width: 2px; height: 2px; background-color: rgb(255, 0, 0); }
#green { position: absolute; left: 6px; top: 4px; width: 2px; height: 2px; background-color: rgb(0, 255, 0); }
</style></head><body><div id="red"></div><div id="green"></div></body></html>"#,
        &manifest,
    )
    .unwrap();
    let document = Handle::<NodeAsset>::new(acacia_core::AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&document));
    assert!(acacia_loader::engine::handle_set_loaded(&document, compiled));
    let mut world = World::new();
    world.register_event::<AssetEvent>();
    world.register_component::<UICanvas>("UICanvas");
    world.insert_resource(WindowState {
        width: SIZE,
        height: SIZE,
        scale_factor,
        ..Default::default()
    });
    world.insert_resource(UIFrameContext::default());
    world.insert_resource(UIDocumentStore::new());
    world.insert_resource(acacia_text::FontSystem::new());
    world.insert_resource(acacia_text::GlyphAtlas::new());
    world.insert_resource(UIDrawList::new());
    world.insert_resource(UIOverlayDrawList::new());
    world.insert_resource(UIScreenCameraDrawList::new());
    world.insert_resource(UIWorldSpaceDrawList::new());
    let entity = world.spawn();
    // 64x64 physical target against [20, 20] reference (64 / 20 = 3.2) floors to k = 3,
    // expanding layout_size to (64 / 3, 64 / 3) so every 1x1 layout pixel maps to 3x3 physical pixels.
    world.add_component(
        entity,
        UICanvas::default()
            .with_document_id_handle(document)
            .with_mode(RenderMode::ScreenSpaceOverlay)
            .with_scale_mode(CanvasScaleMode::ScaleWithScreenSize)
            .with_target_window(PRIMARY_WINDOW_ID)
            .with_reference_resolution(Vector2::new(20.0, 20.0))
            .with_screen_match_mode(CanvasScreenMatchMode::Expand)
            .with_integer_scale(true)
            .with_depth_test(false),
    );
    ui_canvas_sync_system(&mut world);
    ui_frame_context_system(&mut world);
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    ui_text_shaping_system(&mut world);
    ui_paint_system(&mut world);
    let list = world.remove_resource::<UIDrawList>().unwrap();
    let entries = world.remove_resource::<UIOverlayDrawList>().unwrap();
    render_configured(gpu, list, TextureFormat::Rgba8Unorm, CanvasMode::Overlay, |world| {
        world.insert_resource(WindowState {
            width: SIZE,
            height: SIZE,
            scale_factor,
            ..Default::default()
        });
        world.insert_resource(entries);
    })
}

#[test]
fn integer_scaled_canvas_draws_exact_whole_pixel_blocks_across_fractional_viewports() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let one_x = render_integer_scaled_boxes(&gpu, 1.0);
    let fractional_hidpi = render_integer_scaled_boxes(&gpu, 1.5);
    assert_eq!(
        one_x, fractional_hidpi,
        "physical-pixel quantization must draw identical pixels regardless of OS logical DPI scale"
    );

    for y in 0..SIZE {
        for x in 0..SIZE {
            let expected = if (12..18).contains(&x) && (12..18).contains(&y) {
                [255, 0, 0, 255]
            } else if (18..24).contains(&x) && (12..18).contains(&y) {
                [0, 255, 0, 255]
            } else {
                [0, 0, 0, 255]
            };
            assert_pixel(&one_x, [x, y], expected, 1);
        }
    }
}

fn render_integer_scaled_gradient_and_shadow(gpu: &GpuDevice) -> Vec<u8> {
    let manifest = acacia_ui_compiler::assemble_authoring_manifest(&[]).unwrap();
    let compiled = acacia_ui_compiler::compile_ui_document(
        "integer-scale-gradient-shadow.html",
        r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#grad {
    position: absolute; left: 4px; top: 8px; width: 2px; height: 2px;
    background-image: linear-gradient(to right, rgb(0, 0, 255), rgb(0, 0, 255));
    box-shadow: 4px 0 0 rgb(255, 255, 0);
}
</style></head><body><div id="grad"></div></body></html>"#,
        &manifest,
    )
    .unwrap();
    let document = Handle::<NodeAsset>::new(acacia_core::AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&document));
    assert!(acacia_loader::engine::handle_set_loaded(&document, compiled));
    let mut world = World::new();
    world.register_event::<AssetEvent>();
    world.register_component::<UICanvas>("UICanvas");
    world.insert_resource(WindowState {
        width: SIZE,
        height: SIZE,
        scale_factor: 1.0,
        ..Default::default()
    });
    world.insert_resource(UIFrameContext::default());
    world.insert_resource(UIDocumentStore::new());
    world.insert_resource(acacia_text::FontSystem::new());
    world.insert_resource(acacia_text::GlyphAtlas::new());
    world.insert_resource(UIDrawList::new());
    world.insert_resource(UIOverlayDrawList::new());
    world.insert_resource(UIScreenCameraDrawList::new());
    world.insert_resource(UIWorldSpaceDrawList::new());
    let entity = world.spawn();
    world.add_component(
        entity,
        UICanvas::default()
            .with_document_id_handle(document)
            .with_mode(RenderMode::ScreenSpaceOverlay)
            .with_scale_mode(CanvasScaleMode::ScaleWithScreenSize)
            .with_target_window(PRIMARY_WINDOW_ID)
            .with_reference_resolution(Vector2::new(20.0, 20.0))
            .with_screen_match_mode(CanvasScreenMatchMode::Expand)
            .with_integer_scale(true)
            .with_depth_test(false),
    );
    ui_canvas_sync_system(&mut world);
    ui_frame_context_system(&mut world);
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    ui_text_shaping_system(&mut world);
    ui_paint_system(&mut world);
    let list = world.remove_resource::<UIDrawList>().unwrap();
    let entries = world.remove_resource::<UIOverlayDrawList>().unwrap();
    render_configured(gpu, list, TextureFormat::Rgba8Unorm, CanvasMode::Overlay, |world| {
        world.insert_resource(WindowState {
            width: SIZE,
            height: SIZE,
            scale_factor: 1.0,
            ..Default::default()
        });
        world.insert_resource(entries);
    })
}

#[test]
fn integer_scaled_gradient_and_unblurred_shadow_draw_exact_whole_pixel_blocks() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let pixels = render_integer_scaled_gradient_and_shadow(&gpu);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let expected = if (12..18).contains(&x) && (24..30).contains(&y) {
                [0, 0, 255, 255]
            } else if (24..30).contains(&x) && (24..30).contains(&y) {
                [255, 255, 0, 255]
            } else {
                [0, 0, 0, 255]
            };
            assert_pixel(&pixels, [x, y], expected, 1);
        }
    }
}
