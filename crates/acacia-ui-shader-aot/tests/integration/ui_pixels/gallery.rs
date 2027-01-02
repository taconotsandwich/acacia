use super::{CanvasMode, SIZE, assert_pixel, configured_world, render_configured, render_prepared};
use acacia_app::{SortLayer, SortOrder};
use acacia_core::Vector4;
use acacia_core::engine::EntityBits;
use acacia_ecs::World;
use acacia_text::GlyphAtlas;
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

const RED: [u8; 32] = [
    255, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255,
    255, 0, 0, 255,
];

fn resolve(context: &mut UIImageResolveContext<'_>) -> Option<ResolvedUIImage> {
    let data = match context.key() {
        "fixture.png" => RED.to_vec(),
        "mask.png" => [255, 255, 255, 128].repeat(8),
        // Blue on the left half of each row and red on the right.
        "halves.png" => [[0, 0, 255, 255], [0, 0, 255, 255], [255, 0, 0, 255], [255, 0, 0, 255]]
            .concat()
            .repeat(2),
        _ => return None,
    };
    assert!(context.upload_texture(&acacia_image::engine::texture_new(
        4,
        2,
        acacia_image::ImageFormat::Rgba8,
        data,
        Vec::new()
    )));
    Some(ResolvedUIImage {
        uv_min: [0.0; 2],
        uv_max: [1.0; 2],
        size_px: [4.0, 2.0],
    })
}

fn pump(world: &World, sink: &mut UIDynamicFrameSink<'_>) {
    for (source, _) in world.resource::<UIDynamicImageSources>().iter() {
        sink.submit(
            source,
            UIDynamicFrame {
                width: 4,
                height: 2,
                revision: 1,
                payload: acacia_ui_paint::UIDynamicFramePayload::Rgba8(&RED),
            },
        )
        .unwrap();
        let changed = [0, 255, 0, 255].repeat(8);
        sink.submit(
            source,
            UIDynamicFrame {
                width: 4,
                height: 2,
                revision: 1,
                payload: acacia_ui_paint::UIDynamicFramePayload::Rgba8(&changed),
            },
        )
        .unwrap();
        assert_eq!(sink.uploaded_revision(source), Some(1));
    }
}

pub(super) fn authored(css: &str, suffix: &str, dynamic: bool, width: u32) -> World {
    let markup = format!(
        r#"<!DOCTYPE html><html><head><style>
html, body {{ margin: 0; padding: 0; width: 100%; height: 100%; }}
#container {{ width: 100%; height: 64px; container-type: inline-size; }}
#image {{ position: absolute; left: 8px; top: 8px; width: 32px; height: 32px; object-fit: fill; image-rendering: pixelated; }}
{css}
</style></head><body><div id="container"><img id="image" src="fixture.png">{suffix}</div></body></html>"#
    );
    let manifest = acacia_ui_compiler::assemble_authoring_manifest(&[]).unwrap();
    let compiled = acacia_ui_compiler::compile_ui_document("image-gallery.html", &markup, &manifest).unwrap();
    let mut world = World::new();
    world.insert_resource(WindowState {
        width,
        height: SIZE,
        scale_factor: 1.0,
        ..Default::default()
    });
    world.insert_resource(UIFrameContext::default());
    world.insert_resource(UIDocumentStore::new());
    world.insert_resource(acacia_text::FontSystem::new());
    world.insert_resource(GlyphAtlas::new());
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
    if dynamic {
        let handle = state.element_handle(&world, "image").unwrap();
        let node = state.resolve(&world, handle).unwrap();
        state.set_dynamic_image_slot(
            &mut world,
            node,
            Some(UIDynamicSourceId::new(PRIMARY_WINDOW_ID, handle)),
        );
    }
    world.resource_mut::<UIDocumentStore>().insert(entity, state);
    settle(&mut world);
    world
}

fn settle(world: &mut World) {
    ui_frame_context_system(world);
    ui_style_resolution_system(world);
    ui_layout_system(world);
    ui_text_shaping_system(world);
    ui_paint_system(world);
}

pub(super) fn draw(gpu: &acacia_gpu::GpuDevice, world: &mut World) -> Vec<u8> {
    let list = world.remove_resource::<UIDrawList>().unwrap();
    let entries = world.remove_resource::<UIOverlayDrawList>().unwrap();
    let mut sources = UIDynamicImageSources::new();
    for batch in &list.batches {
        if let Some(UIImageSource::Dynamic(source)) = batch.image_source {
            sources.register(source, UIDynamicSourceFormat::Rgba8);
        }
    }
    // Text samples the glyphs paint placed in the fixture's atlas, so the frame
    // draws with that atlas, and the fixture gets it back for its next paint.
    let atlas = world.remove_resource::<GlyphAtlas>().unwrap();
    let (format, mode) = (acacia_rhi::TextureFormat::Rgba8Unorm, CanvasMode::Overlay);
    let (mut frame, feature) = configured_world(gpu, list, format, mode, |world| {
        world.insert_resource(entries);
        world.insert_resource(atlas);
        world.insert_resource(acacia_loader::AssetServer::new());
        let mut resolvers = UIImageResolvers::new();
        resolvers.register(resolve);
        world.insert_resource(resolvers);
        world.insert_resource(sources);
        let mut pumps = UIDynamicFramePumps::new();
        pumps.register(pump);
        world.insert_resource(pumps);
    });
    let pixels = render_prepared(gpu, &frame, feature.as_ref(), format, mode, [SIZE; 2]);
    world.insert_resource(frame.remove_resource::<GlyphAtlas>().unwrap());
    world.insert_resource(UIDrawList::new());
    world.insert_resource(UIOverlayDrawList::new());
    pixels
}

#[test]
fn authored_static_and_dynamic_images_share_fit_transform_clip_mask_and_filter_pixels() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let cases = [
        (
            "#image { object-fit: contain; object-position: center; }",
            [24, 24],
            [255, 0, 0, 255],
            [24, 10],
        ),
        (
            "#image { object-fit: cover; translate: 8px 4px; }",
            [24, 24],
            [255, 0, 0, 255],
            [10, 10],
        ),
        ("#image { clip-path: circle(40%); }", [24, 24], [255, 0, 0, 255], [9, 9]),
        (
            "#image { mask-image: url(mask.png); mask-mode: alpha; }",
            [24, 24],
            [128, 0, 0, 255],
            [4, 4],
        ),
        (
            "#image { filter: brightness(50%); }",
            [24, 24],
            [128, 0, 0, 255],
            [4, 4],
        ),
        (
            "#image { mask-image: url(mask.png); clip-path: circle(40%); filter: brightness(50%); translate: 4px; }",
            [28, 24],
            [64, 0, 0, 255],
            [13, 9],
        ),
        ("#image { opacity: 0.5; }", [24, 24], [128, 0, 0, 255], [4, 4]),
    ];
    for (css, inside, expected, outside) in cases {
        let mut static_world = authored(css, "", false, SIZE);
        let mut dynamic_world = authored(css, "", true, SIZE);
        let static_pixels = draw(&gpu, &mut static_world);
        let dynamic_pixels = draw(&gpu, &mut dynamic_world);
        assert_eq!(static_pixels, dynamic_pixels, "static/dynamic composition for {css}");
        eprintln!("authored pixel case: {css}");
        assert_pixel(&static_pixels, inside, expected, 2);
        assert_pixel(&static_pixels, outside, [0, 0, 0, 255], 1);
    }
}

#[test]
fn authored_backdrop_filters_read_static_and_dynamic_image_pixels() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let css = "#glass { position: absolute; left: 16px; top: 16px; width: 16px; height: 16px; backdrop-filter: brightness(50%); clip-path: circle(50%); }";
    for dynamic in [false, true] {
        let mut world = authored(css, "<div id=\"glass\"></div>", dynamic, SIZE);
        let pixels = draw(&gpu, &mut world);
        assert_pixel(&pixels, [24, 24], [128, 0, 0, 255], 2);
        assert_pixel(&pixels, [16, 16], [255, 0, 0, 255], 1);
        assert_pixel(&pixels, [10, 24], [255, 0, 0, 255], 1);
    }
}

#[test]
fn authored_image_pixels_follow_responsive_container_changes() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let css = "@container (max-width: 40px) { #image { width: 16px; } } @media (max-width: 40px) { #image { height: 16px; } }";
    for dynamic in [false, true] {
        let mut world = authored(css, "", dynamic, SIZE);
        let wide = draw(&gpu, &mut world);
        assert_pixel(&wide, [32, 32], [255, 0, 0, 255], 1);
        world.resource_mut::<WindowState>().width = 32;
        settle(&mut world);
        let narrow = draw(&gpu, &mut world);
        assert_pixel(&narrow, [16, 16], [255, 0, 0, 255], 1);
        assert_pixel(&narrow, [32, 32], [0, 0, 0, 255], 1);
    }
}

fn lifecycle_pump(world: &World, sink: &mut UIDynamicFrameSink<'_>) {
    for (source, _) in world.resource::<UIDynamicImageSources>().iter() {
        sink.submit(
            source,
            UIDynamicFrame {
                width: 4,
                height: 2,
                revision: 1,
                payload: acacia_ui_paint::UIDynamicFramePayload::Rgba8(&RED),
            },
        )
        .unwrap();
        let green = [0, 255, 0, 255].repeat(8);
        sink.submit(
            source,
            UIDynamicFrame {
                width: 4,
                height: 2,
                revision: 1,
                payload: acacia_ui_paint::UIDynamicFramePayload::Rgba8(&green),
            },
        )
        .unwrap();
        assert_eq!(sink.uploaded_revision(source), Some(1));
        let width = world
            .resource::<acacia_gpu::GpuDevice>()
            .limits()
            .max_texture_dimension_2d
            + 1;
        let oversized = vec![0; width as usize * 4];
        assert!(matches!(
            sink.submit(
                source,
                UIDynamicFrame {
                    width,
                    height: 1,
                    revision: 2,
                    payload: acacia_ui_paint::UIDynamicFramePayload::Rgba8(&oversized)
                }
            ),
            Err(UIDynamicSourceError::Gpu(_))
        ));
        assert_eq!(sink.uploaded_revision(source), Some(1));
        sink.submit(
            source,
            UIDynamicFrame {
                width: 2,
                height: 2,
                revision: 2,
                payload: acacia_ui_paint::UIDynamicFramePayload::Rgba8(&green[..16]),
            },
        )
        .unwrap();
        assert_eq!(sink.uploaded_revision(source), Some(2));
    }
}

#[test]
fn dynamic_image_gpu_lifecycle_rejects_oversized_frames_and_retires_recycled_handles() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut fixture = authored("#image { mask-image: url(mask.png); }", "", true, SIZE);
    let list = fixture.remove_resource::<UIDrawList>().unwrap();
    let entries = fixture.remove_resource::<UIOverlayDrawList>().unwrap();
    let source = list
        .batches
        .iter()
        .find_map(|batch| match batch.image_source {
            Some(UIImageSource::Dynamic(source)) => Some(source),
            _ => None,
        })
        .unwrap();
    let pixels = render_configured(
        &gpu,
        list,
        acacia_rhi::TextureFormat::Rgba8Unorm,
        CanvasMode::Overlay,
        |world| {
            world.insert_resource(entries);
            world.insert_resource(acacia_loader::AssetServer::new());
            let mut resolvers = UIImageResolvers::new();
            resolvers.register(resolve);
            world.insert_resource(resolvers);
            let mut sources = UIDynamicImageSources::new();
            sources.register(source, UIDynamicSourceFormat::Rgba8);
            world.insert_resource(sources);
            let mut pumps = UIDynamicFramePumps::new();
            pumps.register(lifecycle_pump);
            world.insert_resource(pumps);
            ui_gpu_upload_system(world);
            assert_eq!(world.resource::<UIGpuBuffers>().dynamic_revision(source), Some(2));
            assert_eq!(world.resource::<UIGpuBuffers>().dynamic_source_count(), 1);
            assert!(
                world
                    .resource::<UIGpuBuffers>()
                    .has_image_source(&UIImageSource::Key("mask.png".into()))
            );
            world.resource_mut::<UIDynamicImageSources>().unregister(source);
            ui_gpu_upload_system(world);
            assert_eq!(world.resource::<UIGpuBuffers>().dynamic_source_count(), 0);
            assert!(!world.resource::<UIGpuBuffers>().has_dynamic_source(source));
            assert!(
                world
                    .resource::<UIGpuBuffers>()
                    .has_image_source(&UIImageSource::Key("mask.png".into()))
            );
            let mut replacement = source;
            replacement.element =
                acacia_core::Entity::new(replacement.element.index(), replacement.element.generation() + 1);
            world
                .resource_mut::<UIDynamicImageSources>()
                .register(replacement, UIDynamicSourceFormat::Rgba8);
            for batch in &mut world.resource_mut::<UIDrawList>().batches {
                if batch.image_source == Some(UIImageSource::Dynamic(source)) {
                    batch.image_source = Some(UIImageSource::Dynamic(replacement));
                }
            }
            ui_gpu_upload_system(world);
            assert_eq!(world.resource::<UIGpuBuffers>().dynamic_source_count(), 1);
            assert_eq!(world.resource::<UIGpuBuffers>().dynamic_revision(source), None);
            assert_eq!(world.resource::<UIGpuBuffers>().dynamic_revision(replacement), Some(2));
        },
    );
    assert_pixel(&pixels, [24, 24], [0, 128, 0, 255], 2);
}

#[test]
fn authored_vector_path_has_fractional_edge_coverage_and_round_caps() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let css = "#image { display: none; } \
               svg { position: absolute; width: 64px; height: 64px; color: red; } \
               path { fill: none; stroke: currentColor; stroke-linecap: round; stroke-linejoin: round; }";
    let mut world = authored(
        css,
        r#"<svg><path d="M 8 16.25 L 56 16.25" stroke-width="2"></path></svg>"#,
        false,
        SIZE,
    );
    let pixels = draw(&gpu, &mut world);
    assert_pixel(&pixels, [32, 16], [255, 0, 0, 255], 2);
    assert_pixel(&pixels, [32, 15], [191, 0, 0, 255], 3);
    assert_pixel(&pixels, [32, 17], [64, 0, 0, 255], 3);
    assert_pixel(&pixels, [32, 18], [0, 0, 0, 255], 1);
    assert!(
        super::pixel(&pixels, [7, 16])[0] > 128,
        "round cap extends past endpoint"
    );
    assert_pixel(&pixels, [5, 16], [0, 0, 0, 255], 1);
}

#[test]
fn authored_vector_curve_keeps_opacity_inside_shaped_clips() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let css = "#image { display: none; } \
               svg { position: absolute; width: 64px; height: 64px; color: red; opacity: 0.5; \
               clip-path: circle(20px at 32px 32px); } \
               path { fill: none; stroke: currentColor; stroke-linecap: round; stroke-linejoin: round; }";
    let mut world = authored(
        css,
        r#"<svg><path d="M 8 16 C 24 16 40 48 56 48" stroke-width="4"></path></svg>"#,
        false,
        SIZE,
    );
    let pixels = draw(&gpu, &mut world);
    assert_pixel(&pixels, [32, 32], [128, 0, 0, 255], 3);
    assert_pixel(&pixels, [8, 16], [0, 0, 0, 255], 1);
    assert_pixel(&pixels, [32, 16], [0, 0, 0, 255], 1);
}

#[test]
fn authored_vector_path_strokes_whole_edges_between_sharp_joins_after_a_clipped_sibling() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let css = "#image { display: none; } \
               .cut { position: absolute; left: 8px; top: 8px; width: 48px; height: 48px; \
               background-color: blue; clip-path: polygon(24px 0, 48px 48px, 0 48px); } \
               svg { position: absolute; left: 8px; top: 8px; width: 48px; height: 48px; color: red; } \
               path { fill: none; stroke: currentColor; stroke-linecap: round; stroke-linejoin: round; }";
    let mut world = authored(
        css,
        r#"<div class="cut"></div><svg><path d="M 4 44 L 44 44 L 24 4 Z" stroke-width="2"></path></svg>"#,
        false,
        SIZE,
    );
    let pixels = draw(&gpu, &mut world);
    assert_pixel(&pixels, [32, 40], [0, 0, 255, 255], 1);
    assert_pixel(&pixels, [4, 4], [0, 0, 0, 255], 1);
    for middle in [[32, 51], [42, 32], [21, 32]] {
        assert_pixel(&pixels, middle, [255, 0, 0, 255], 2);
    }
}

#[test]
fn authored_vector_fill_covers_its_inside_and_softens_its_edge_outward() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let css = "#image { display: none; } svg { position: absolute; width: 64px; height: 64px; } \
               path { fill: #00ff00; }";
    let mut world = authored(
        css,
        r#"<svg><path d="M 16.75 16 H 48 V 48 H 16.75 Z" stroke-width="0"></path></svg>"#,
        false,
        SIZE,
    );
    let pixels = draw(&gpu, &mut world);
    assert_pixel(&pixels, [32, 32], [0, 255, 0, 255], 2);
    assert_pixel(&pixels, [17, 32], [0, 255, 0, 255], 2);
    // The edge lies a quarter pixel into pixel 16, whose middle is a quarter
    // pixel outside it: a quarter covered, and none of the next one out.
    assert_pixel(&pixels, [16, 32], [0, 64, 0, 255], 3);
    assert_pixel(&pixels, [15, 32], [0, 0, 0, 255], 1);
}

#[test]
fn authored_vector_fill_rule_cuts_a_hole_under_the_stroke() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let css = "#image { display: none; } \
               svg { position: absolute; width: 64px; height: 64px; color: red; } \
               path { fill: #00ff00; stroke: currentColor; \
               stroke-linecap: round; stroke-linejoin: round; fill-rule: evenodd; }";
    let mut world = authored(
        css,
        r#"<svg><path d="M 8 8 H 56 V 56 H 8 Z M 24 24 H 40 V 40 H 24 Z" stroke-width="2"></path></svg>"#,
        false,
        SIZE,
    );
    let pixels = draw(&gpu, &mut world);
    assert_pixel(&pixels, [16, 32], [0, 255, 0, 255], 2);
    assert_pixel(&pixels, [32, 32], [0, 0, 0, 255], 1);
    for edge in [[8, 32], [24, 32], [39, 32], [32, 55]] {
        assert_pixel(&pixels, edge, [255, 0, 0, 255], 2);
    }
    assert_pixel(&pixels, [4, 32], [0, 0, 0, 255], 1);
}

#[test]
fn a_script_draw_list_paints_its_shapes_and_text_where_it_placed_them() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let css = "#image { display: none; } canvas { display: block; position: absolute; left: 0; top: 0; width: 64px; height: 64px; }";
    let mut world = authored(css, r#"<canvas id="draw"></canvas>"#, false, SIZE);
    let shape = |kind, bounds, fill: [f32; 4], data: &str| acacia_ui_mount::UIDrawItem {
        kind,
        fill_rule: acacia_ui_api::UIFillRule::NonZero,
        bounds,
        fill: acacia_core::Color::new(fill[0], fill[1], fill[2], fill[3]),
        stroke: acacia_core::Color::new(1.0, 0.0, 0.0, 1.0),
        stroke_width: 0.0,
        font_size: 16.0,
        data: data.into(),
    };
    let items = vec![
        acacia_ui_mount::UIDrawItem {
            stroke_width: 2.0,
            ..shape(
                acacia_ui_api::UIDrawKind::Rect,
                Vector4::new(8.0, 8.0, 24.0, 24.0),
                [0.0, 1.0, 0.0, 1.0],
                "",
            )
        },
        shape(
            acacia_ui_api::UIDrawKind::Path,
            Vector4::new(40.0, 8.0, 0.0, 0.0),
            [0.0, 0.0, 1.0, 1.0],
            "M 0 0 H 16 V 16 H 0 Z",
        ),
        shape(
            acacia_ui_api::UIDrawKind::Text,
            Vector4::new(8.0, 40.0, 0.0, 0.0),
            [1.0; 4],
            "W",
        ),
    ];
    let canvas = *world.resource::<UIDocumentStore>().iter().next().unwrap().0;
    UIDocumentStore::with_instance_mut(&mut world, canvas, |world, state| {
        let element = state.element_handle(world, "draw").unwrap();
        assert_eq!(
            acacia_ui_mount::replace_presentation_draw_list(world, state, element, items),
            Ok(true)
        );
    })
    .unwrap();
    settle(&mut world);
    let pixels = draw(&gpu, &mut world);
    assert_pixel(&pixels, [20, 20], [0, 255, 0, 255], 2);
    for edge in [[8, 20], [7, 20], [31, 20], [20, 32]] {
        assert_pixel(&pixels, edge, [255, 0, 0, 255], 2);
    }
    assert_pixel(&pixels, [4, 20], [0, 0, 0, 255], 1);
    assert_pixel(&pixels, [48, 16], [0, 0, 255, 255], 2);
    assert_pixel(&pixels, [36, 16], [0, 0, 0, 255], 1);
    let pixels = pixels.as_slice();
    let lit = (40..60)
        .flat_map(|y| (8..32).map(move |x| super::pixel(pixels, [x, y])))
        .filter(|texel| texel[0] > 128 && texel[1] > 128 && texel[2] > 128)
        .count();
    assert!(lit > 4, "the text item paints its glyph: {lit} lit pixels");
    assert_pixel(pixels, [60, 60], [0, 0, 0, 255], 1);
}

#[test]
fn a_vector_image_fills_its_outlines_fitted_and_cut_to_its_box() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    // Covering the 48 by 24 box scales the 16 pixel drawing three times over
    // and centres it, so only its middle band lands in the box, hole and all.
    let css = "#image { display: none; } #icon { position: absolute; left: 8px; top: 8px; width: 48px; height: 24px; object-fit: cover; }";
    let mut world = authored(css, r#"<img id="icon" src="assets/icon.svg">"#, false, SIZE);
    let shape = |path: &str, even_odd, color: [f32; 4]| acacia_ui_core::UIVectorShape {
        path: path.into(),
        even_odd,
        color: acacia_core::Color::new(color[0], color[1], color[2], color[3]),
    };
    let drawing = acacia_ui_core::UIVectorImage {
        size: [16.0, 16.0],
        shapes: vec![
            shape("M 0 0 H 16 V 4 H 0 Z", false, [0.0, 0.0, 1.0, 1.0]),
            shape(
                "M 0 4 H 16 V 12 H 0 Z M 6 6 H 10 V 10 H 6 Z",
                true,
                [1.0, 0.0, 0.0, 1.0],
            ),
            shape("M 0 12 H 16 V 16 H 0 Z", false, [0.0, 1.0, 0.0, 1.0]),
        ],
    };
    let id = acacia_core::AssetId::new();
    let mut server = acacia_loader::AssetServer::new();
    server.register_loader(acacia_ui_core::UIVectorImageLoader);
    let mut catalog = acacia_loader::DevelopmentCatalog::new();
    let type_name = <acacia_ui_core::UIVectorImage as acacia_core::Asset>::TYPE_NAME;
    catalog.register(id, type_name, "caches/builds/icon.bin", Some("assets/icon.svg"));
    server.add_catalog(catalog);
    let bytes = drawing.to_bytes().unwrap();
    let _held = server.load_from_bytes::<acacia_ui_core::UIVectorImage>(id, &bytes);
    world.insert_resource(server);
    settle(&mut world);
    let pixels = draw(&gpu, &mut world);
    for inside in [[14, 20], [50, 12], [50, 28]] {
        assert_pixel(&pixels, inside, [255, 0, 0, 255], 2);
    }
    // The hole, and the bands the fit pushed above and below the box.
    for outside in [[32, 20], [32, 4], [32, 38], [4, 20]] {
        assert_pixel(&pixels, outside, [0, 0, 0, 255], 1);
    }
}
