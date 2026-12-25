use super::{CanvasMode, SIZE, assert_pixel, pixel, render_configured};
use acacia_app::{SortLayer, SortOrder};
use acacia_ecs::World;
use acacia_gpu::GpuDevice;
use acacia_rhi::TextureFormat;
use acacia_ui_mount::{
    UIDocumentStore,
    canvas::{CanvasScaleMode, CanvasScreenMatchMode, RenderMode},
};
use acacia_ui_paint::*;
use acacia_window::{PRIMARY_WINDOW_ID, WindowState};
use {
    acacia_ui_draw::ui_paint_system, acacia_ui_mount::systems::UIFrameContext,
    acacia_ui_mount::systems::canvas_sync::UICanvasBuildConfig,
    acacia_ui_mount::systems::canvas_sync::build_canvas_state_from_doc,
    acacia_ui_mount::systems::layout::ui_layout_system, acacia_ui_mount::systems::style::ui_style_resolution_system,
    acacia_ui_mount::systems::text::ui_text_shaping_system, acacia_ui_mount::systems::ui_frame_context_system,
};

const COLORS: [[u8; 4]; 3] = [[16, 18, 23, 255], [128, 128, 128, 255], [230, 185, 93, 255]];

fn resolve(context: &mut UIImageResolveContext<'_>) -> Option<ResolvedUIImage> {
    let color = match context.key() {
        "dark.png" => COLORS[0],
        "gray.png" => COLORS[1],
        "gold.png" => COLORS[2],
        "alpha.png" => [255, 255, 255, 128],
        "white.png" => [255; 4],
        _ => return None,
    };
    assert!(context.upload_texture(&acacia_image::engine::texture_new(
        1,
        1,
        acacia_image::ImageFormat::Rgba8,
        color.to_vec(),
        Vec::new()
    )));
    Some(ResolvedUIImage {
        uv_min: [0.0; 2],
        uv_max: [1.0; 2],
        size_px: [1.0; 2],
    })
}

struct DynamicColor([u8; 4]);
impl acacia_ecs::Resource for DynamicColor {}

fn pump(world: &World, sink: &mut UIDynamicFrameSink<'_>) {
    for (source, _) in world.resource::<UIDynamicImageSources>().iter() {
        sink.submit(
            source,
            UIDynamicFrame {
                width: 1,
                height: 1,
                revision: 1,
                payload: acacia_ui_paint::UIDynamicFramePayload::Rgba8(&world.resource::<DynamicColor>().0),
            },
        )
        .unwrap();
    }
}

fn authored(color: usize, effect: &str) -> World {
    let [r, g, b, _] = COLORS[color];
    let image = ["dark.png", "gray.png", "gold.png"][color];
    let markup = format!(
        r#"<!DOCTYPE html><html><head><style>
html, body {{ margin: 0; padding: 0; width: 100%; height: 100%; }}
.swatch {{ position: absolute; top: 8px; width: 12px; height: 16px; {effect} }}
#solid {{ left: 4px; background-color: rgb({r}, {g}, {b}); }}
#gradient {{ left: 18px; background-image: linear-gradient(to right, rgb({r}, {g}, {b}), rgb({r}, {g}, {b})); }}
#static {{ left: 32px; }} #dynamic {{ left: 46px; }}
img {{ object-fit: fill; image-rendering: pixelated; }}
</style></head><body>
<div id="solid" class="swatch"></div><div id="gradient" class="swatch"></div>
<img id="static" class="swatch" src="{image}"><img id="dynamic" class="swatch" src="{image}">
</body></html>"#
    );
    let manifest = acacia_ui_compiler::assemble_authoring_manifest(&[]).unwrap();
    let compiled = acacia_ui_compiler::compile_ui_document("colors.html", &markup, &manifest).unwrap();
    let mut world = World::new();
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
    let mut state = build_canvas_state_from_doc(
        &mut world,
        entity,
        &compiled,
        None,
        UICanvasBuildConfig {
            mode: RenderMode::ScreenSpaceOverlay,
            scale_mode: CanvasScaleMode::ConstantPixelSize,
            target_window: PRIMARY_WINDOW_ID,
            sort_layer: SortLayer::new(1),
            sort_order: SortOrder::new(0),
            target_camera: None,
            world_placement: None,
            reference_resolution: [SIZE as f32; 2],
            screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 1.0,
            world_size: [1.0; 2],
            depth_test: false,
            face_camera: false,
            clock: acacia_core::ClockId::REAL,
        },
    );
    let handle = state.element_handle(&world, "dynamic").unwrap();
    let node = state.resolve(&world, handle).unwrap();
    state.set_dynamic_image_slot(
        &mut world,
        node,
        Some(UIDynamicSourceId::new(PRIMARY_WINDOW_ID, handle)),
    );
    world.resource_mut::<UIDocumentStore>().insert(entity, state);
    ui_frame_context_system(&mut world);
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    ui_text_shaping_system(&mut world);
    ui_paint_system(&mut world);
    world
}

fn draw(gpu: &GpuDevice, color: usize, effect: &str, format: TextureFormat) -> Vec<u8> {
    let mut world = authored(color, effect);
    let list = world.remove_resource::<UIDrawList>().unwrap();
    let entries = world.remove_resource::<UIOverlayDrawList>().unwrap();
    let mut sources = UIDynamicImageSources::new();
    for batch in &list.batches {
        if let Some(UIImageSource::Dynamic(source)) = batch.image_source {
            sources.register(source, UIDynamicSourceFormat::Rgba8);
        }
    }
    render_configured(gpu, list, format, CanvasMode::Overlay, |world| {
        world.insert_resource(entries);
        world.insert_resource(acacia_loader::AssetServer::new());
        let mut resolvers = UIImageResolvers::new();
        resolvers.register(resolve);
        world.insert_resource(resolvers);
        world.insert_resource(sources);
        world.insert_resource(DynamicColor(COLORS[color]));
        let mut pumps = UIDynamicFramePumps::new();
        pumps.register(pump);
        world.insert_resource(pumps);
    })
}

#[test]
fn authored_colors_match_image_texels_on_both_output_encodings() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for format in [TextureFormat::Rgba8Unorm, TextureFormat::Rgba8UnormSrgb] {
        for (color, expected) in COLORS.into_iter().enumerate() {
            for effect in [
                "",
                "filter: opacity(100%);",
                "mask-image: url(white.png); mask-mode: luminance;",
            ] {
                eprintln!("opaque CSS colors {expected:?}, {format:?}, {effect}");
                let pixels = draw(&gpu, color, effect, format);
                for x in [10, 24, 38, 52] {
                    assert_pixel(&pixels, [x, 16], expected, 1);
                }
            }
        }
    }
}

#[test]
fn authored_color_alpha_matches_image_alpha_through_blends_and_masks() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for format in [TextureFormat::Rgba8Unorm, TextureFormat::Rgba8UnormSrgb] {
        for (effect, encoded, srgb) in [
            ("opacity: 0.5;", 64, 92),
            ("mask-image: url(alpha.png); mask-mode: alpha;", 64, 93),
            ("mask-image: url(gray.png); mask-mode: luminance;", 28, 61),
        ] {
            let pixels = draw(&gpu, 1, effect, format);
            // Each target retains its established attachment blend space. The
            // authored paint and sampled image must agree within that target.
            let reference = pixel(&pixels, [38, 16]);
            let expected = if format.is_srgb() { srgb } else { encoded };
            assert_pixel(&pixels, [38, 16], [expected, expected, expected, 255], 1);
            eprintln!("color coverage {format:?}, {effect}: {reference:?}");
            for x in [10, 24, 52] {
                assert_pixel(&pixels, [x, 16], reference, 2);
            }
        }
    }
}
