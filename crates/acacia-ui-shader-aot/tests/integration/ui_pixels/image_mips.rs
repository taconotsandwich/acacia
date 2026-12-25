//! Mip selection at image edges and tile seams, and where those edges fall.
//!
//! A 64 px image drawn at 16 px reads mip level 2 on every pixel it covers.
//! Each level of the fixture has a colour of its own, so a pixel that read any
//! other level shows by its colour: a derivative taken across an edge or a
//! seam lands on the 1x1 level.

use super::{CanvasMode, SIZE, gallery, pixel, render_configured};
use acacia_app::{SortLayer, SortOrder};
use acacia_ecs::World;
use acacia_ui_api::UIObjectFit;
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

const LEVEL_2: [u8; 4] = [0, 255, 0, 255];

/// One colour per level, from the 64x64 base to the 1x1 level.
const LEVELS: [[u8; 4]; 7] = [
    [0, 0, 255, 255],
    [0, 0, 255, 255],
    LEVEL_2,
    [0, 0, 255, 255],
    [0, 0, 255, 255],
    [0, 0, 255, 255],
    [255, 0, 0, 255],
];

fn resolve(context: &mut UIImageResolveContext<'_>) -> Option<ResolvedUIImage> {
    if context.key() != "levels.png" {
        return None;
    }
    let level = |index: usize| {
        let side = 64u32 >> index;
        acacia_image::ImageMip {
            width: side,
            height: side,
            data: LEVELS[index].repeat((side * side) as usize),
        }
    };
    let base = level(0);
    assert!(context.upload_texture(&acacia_image::engine::texture_new(
        base.width,
        base.height,
        acacia_image::ImageFormat::Rgba8,
        base.data,
        (1..LEVELS.len()).map(level).collect()
    )));
    Some(ResolvedUIImage {
        uv_min: [0.0; 2],
        uv_max: [1.0; 2],
        size_px: [64.0; 2],
    })
}

fn mips(rendering: &str) -> String {
    format!(
        r#"<!DOCTYPE html><html><head><style>
html, body {{ margin: 0; padding: 0; width: 100%; height: 100%; }}
#image {{ position: absolute; left: 9px; top: 9px; width: 16px; height: 16px; object-fit: fill; {rendering} }}
#tiles {{ position: absolute; left: 9px; top: 33px; width: 48px; height: 16px; background-image: url(levels.png); background-size: 16px 16px; background-repeat: repeat; {rendering} }}
</style></head><body><img id="image" src="levels.png"><div id="tiles"></div></body></html>"#
    )
}

fn authored(markup: &str, scale_factor: f64) -> World {
    let manifest = acacia_ui_compiler::assemble_authoring_manifest(&[]).unwrap();
    let compiled = acacia_ui_compiler::compile_ui_document("image-mips.html", markup, &manifest).unwrap();
    let mut world = World::new();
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
    let state = build_canvas_state_from_doc(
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
    world.resource_mut::<UIDocumentStore>().insert(entity, state);
    ui_frame_context_system(&mut world);
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    ui_text_shaping_system(&mut world);
    ui_paint_system(&mut world);
    world
}

fn draw(gpu: &acacia_gpu::GpuDevice, markup: &str) -> Vec<u8> {
    draw_at(gpu, markup, 1.0)
}

/// [`draw`], in a window of the same physical size at `scale_factor`. The
/// window goes along with the canvas laid out against it, which is drawn
/// across it.
fn draw_at(gpu: &acacia_gpu::GpuDevice, markup: &str, scale_factor: f64) -> Vec<u8> {
    let mut world = authored(markup, scale_factor);
    let list = world.remove_resource::<UIDrawList>().unwrap();
    let entries = world.remove_resource::<UIOverlayDrawList>().unwrap();
    let window = world.remove_resource::<WindowState>().unwrap();
    render_configured(
        gpu,
        list,
        acacia_rhi::TextureFormat::Rgba8Unorm,
        CanvasMode::Overlay,
        |world| {
            world.insert_resource(entries);
            world.insert_resource(window);
            world.insert_resource(acacia_loader::AssetServer::new());
            let mut resolvers = UIImageResolvers::new();
            resolvers.register(resolve);
            world.insert_resource(resolvers);
        },
    )
}

#[test]
fn images_read_one_mip_level_up_to_their_edges_and_tile_seams() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    // Odd origins pair every edge pixel with a pixel outside the image in its
    // 2x2 quad, and put both tile seams inside a quad.
    let image = (9..25).flat_map(|y| (9..25).map(move |x| [x, y]));
    let tiles = (33..49).flat_map(|y| (9..57).map(move |x| [x, y]));
    let covered: Vec<[u32; 2]> = image.chain(tiles).collect();
    for rendering in ["", "image-rendering: pixelated;"] {
        let pixels = draw(&gpu, &mips(rendering));
        let wrong: Vec<_> = covered
            .iter()
            .map(|&point| (point, pixel(&pixels, point)))
            .filter(|&(_, color)| color != LEVEL_2)
            .collect();
        assert!(wrong.is_empty(), "{rendering:?}: not mip level 2: {wrong:?}");
        for point in [[8, 16], [25, 16], [16, 8], [16, 25], [8, 40], [57, 40]] {
            assert_eq!(pixel(&pixels, point), [0, 0, 0, 255], "{rendering:?}: {point:?}");
        }
    }
}

/// The shader keeps a pixel of a fitted image by where the pixel's centre
/// falls against the image's box, and the two triangles of the quad each work
/// that centre out for themselves. Contain centres the 40 px image in a 61 px
/// box, ten and a half pixels in from each side, so both its edges are on
/// pixel centres. The quad's diagonal crosses each edge part way down: the
/// rows above the crossing are one triangle's and the rows below the other's,
/// and where the two disagreed the edge stepped a column.
#[test]
fn a_centred_image_starts_and_ends_on_one_column_on_every_row() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let markup = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#image { position: absolute; left: 2px; top: 9px; width: 61px; height: 40px; object-fit: contain; }
</style></head><body><img id="image" src="levels.png"></body></html>"#;
    let pixels = draw(&gpu, markup);
    assert_one_span_per_row(&pixels, 9..49);
}

/// A layout pixel is a whole target pixel only at a whole scale. At 1.25 the
/// 32 px image centred in a 41 px box starts four and a half layout pixels
/// in, which rounds to six from the canvas edge: seven and a half target
/// pixels, on a pixel centre again.
#[test]
fn a_centred_image_at_a_fractional_scale_starts_and_ends_on_one_column_on_every_row() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let markup = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#image { position: absolute; left: 1px; top: 9px; width: 41px; height: 32px; object-fit: contain; }
</style></head><body><img id="image" src="levels.png"></body></html>"#;
    let pixels = draw_at(&gpu, markup, 1.25);
    assert_one_span_per_row(&pixels, 12..50);
}

/// Asserts every row in `rows` covers the same first and last column.
fn assert_one_span_per_row(pixels: &[u8], rows: std::ops::Range<u32>) {
    let covered = |y: u32| {
        let columns: Vec<u32> = (0..SIZE).filter(|&x| pixel(pixels, [x, y]) != [0, 0, 0, 255]).collect();
        (columns.first().copied(), columns.last().copied())
    };
    let rows: Vec<_> = rows.map(|y| (y, covered(y))).collect();
    let first = rows[0].1;
    assert!(first.0.is_some(), "the image drew nothing: {rows:?}");
    let ragged: Vec<_> = rows.iter().filter(|(_, row)| *row != first).collect();
    assert!(ragged.is_empty(), "rows not spanning {first:?}: {ragged:?}");
}

/// Offers a 40x40 planar frame of full-scale luma, which these colour
/// parameters show as white, letterboxed the way a video's owner fits it: the
/// fit is folded into the transform from quad to plane.
fn planar_pump(world: &World, sink: &mut UIDynamicFrameSink<'_>) {
    let centre = UIBackgroundPositionAxis::Offset(UIImageLength::Percent(50.0));
    let fit = UIObjectImageLayout {
        fit: UIObjectFit::Contain,
        position: [centre, centre],
    }
    .sample_transform([40.0, 40.0], [61.0, 40.0]);
    for (source, _) in world.resource::<UIDynamicImageSources>().iter() {
        let frame = UIDynamicPlanarFrame {
            y: &[255; 1600],
            u: &[128; 400],
            v: &[128; 400],
            y_stride: 40,
            uv_stride: 20,
            // Luma straight to all three channels, with a linear curve.
            yuv_conversion_matrix: [
                1.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0,
            ],
            gamut_conversion_matrix: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
            src_transfer_function: [1.0, 0.0, 1.0, 1.0],
            sample_transform: fit,
        };
        let offered = UIDynamicFrame {
            width: 40,
            height: 40,
            revision: 1,
            payload: UIDynamicFramePayload::Yuv420Planar(frame),
        };
        sink.submit(source, offered).unwrap();
    }
}

/// A planar frame is fitted by its owner rather than by paint: a video folds
/// contain into the transform from quad to plane, over a quad paint is told
/// not to fit, and the shader drops what lands outside the plane. Centred in
/// a 61 px box, the 40 px picture's edges are on pixel centres just as the
/// image's above were, so the quad's diagonal stepped them a column.
#[test]
fn a_centred_planar_picture_starts_and_ends_on_one_column_on_every_row() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let css = "#image { left: 2px; top: 9px; width: 61px; height: 40px; }";
    let mut world = gallery::authored(css, "", true, SIZE);
    let mut list = world.remove_resource::<UIDrawList>().unwrap();
    let entries = world.remove_resource::<UIOverlayDrawList>().unwrap();
    for image in &mut list.image_instances {
        image.placement = UIImagePlacement::Authored;
    }
    let mut sources = UIDynamicImageSources::new();
    for batch in &list.batches {
        if let Some(UIImageSource::Dynamic(source)) = batch.image_source {
            sources.register(source, UIDynamicSourceFormat::Yuv420Planar);
        }
    }
    let pixels = render_configured(
        &gpu,
        list,
        acacia_rhi::TextureFormat::Rgba8Unorm,
        CanvasMode::Overlay,
        |world| {
            world.insert_resource(entries);
            world.insert_resource(acacia_loader::AssetServer::new());
            world.insert_resource(sources);
            let mut pumps = UIDynamicFramePumps::new();
            pumps.register(planar_pump);
            world.insert_resource(pumps);
        },
    );
    assert_one_span_per_row(&pixels, 9..49);
}
