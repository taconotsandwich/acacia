//! Mip selection at image edges and tile seams, and where those edges fall.
//!
//! A 64 px image drawn at 16 px reads mip level 2 on every pixel it covers.
//! Each level of the fixture has a colour of its own, so a pixel that read any
//! other level shows by its colour: a derivative taken across an edge or a
//! seam lands on the 1x1 level.

use super::{pixel, render_configured, CanvasMode, SIZE};
use acacia_ecs::World;
use acacia_ui::systems::*;
use acacia_ui::{
    canvas::{CanvasScaleMode, CanvasScreenMatchMode, RenderMode},
    UiDocumentStore,
};
use acacia_ui_paint::*;
use acacia_window::{WindowState, PRIMARY_WINDOW_ID};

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

fn resolve(context: &mut UiImageResolveContext<'_>) -> Option<ResolvedUiImage> {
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
    assert!(context.upload_texture(&acacia_image::Texture {
        width: base.width,
        height: base.height,
        format: acacia_image::ImageFormat::Rgba8,
        data: base.data,
        mips: (1..LEVELS.len()).map(level).collect(),
    }));
    Some(ResolvedUiImage {
        uv_min: [0.0; 2],
        uv_max: [1.0; 2],
        size_px: [64.0; 2],
    })
}

fn mips(rendering: &str) -> String {
    format!(
        r#"<html><head><style>
html, body {{ margin: 0; padding: 0; width: 100%; height: 100%; }}
#image {{ position: absolute; left: 9px; top: 9px; width: 16px; height: 16px; object-fit: fill; {rendering} }}
#tiles {{ position: absolute; left: 9px; top: 33px; width: 48px; height: 16px; background-image: url(levels.png); background-size: 16px 16px; background-repeat: repeat; {rendering} }}
</style></head><body><img id="image" src="levels.png"><div id="tiles"></div></body></html>"#
    )
}

fn authored(markup: &str) -> World {
    let manifest = acacia_ui_compiler::assemble_authoring_manifest(&[]).unwrap();
    let compiled =
        acacia_ui_compiler::compile_ui_document("image-mips.html", markup, &manifest).unwrap();
    let state = build_canvas_state_from_doc(
        &compiled,
        None,
        UICanvasBuildConfig {
            mode: RenderMode::ScreenSpaceOverlay,
            scale_mode: CanvasScaleMode::ConstantPixelSize,
            target_window: PRIMARY_WINDOW_ID,
            sort_order: 0,
            target_camera: None,
            world_placement: None,
            reference_resolution: [SIZE as f32; 2],
            screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 1.0,
            world_size: [1.0; 2],
            depth_test: false,
            face_camera: false,
        },
    );
    let mut world = World::new();
    world.insert_resource(WindowState {
        width: SIZE,
        height: SIZE,
        scale_factor: 1.0,
        ..Default::default()
    });
    world.insert_resource(UiFrameContext::default());
    world.insert_resource(UiDocumentStore::new());
    world.insert_resource(acacia_ui_text::FontSystem::new());
    world.insert_resource(acacia_ui_text::GlyphAtlas::new());
    world.insert_resource(UiDrawList::new());
    world.insert_resource(UiOverlayDrawList::new());
    world.insert_resource(UiScreenCameraDrawList::new());
    world.insert_resource(UiWorldSpaceDrawList::new());
    let entity = world.spawn();
    world
        .resource_mut::<UiDocumentStore>()
        .insert(entity, state);
    ui_frame_context_system(&mut world);
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    ui_text_shaping_system(&mut world);
    ui_paint_system(&mut world);
    world
}

fn draw(gpu: &acacia_gpu::GpuDevice, markup: &str) -> Vec<u8> {
    let mut world = authored(markup);
    let list = world.remove_resource::<UiDrawList>().unwrap();
    let entries = world.remove_resource::<UiOverlayDrawList>().unwrap();
    render_configured(
        gpu,
        list,
        acacia_gpu::TextureFormat::Rgba8Unorm,
        CanvasMode::Overlay,
        |world| {
            world.insert_resource(entries);
            world.insert_resource(acacia_loader::AssetServer::new());
            let mut resolvers = UiImageResolvers::new();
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
        assert!(
            wrong.is_empty(),
            "{rendering:?}: not mip level 2: {wrong:?}"
        );
        for point in [[8, 16], [25, 16], [16, 8], [16, 25], [8, 40], [57, 40]] {
            assert_eq!(
                pixel(&pixels, point),
                [0, 0, 0, 255],
                "{rendering:?}: {point:?}"
            );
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
    let markup = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#image { position: absolute; left: 2px; top: 9px; width: 61px; height: 40px; object-fit: contain; }
</style></head><body><img id="image" src="levels.png"></body></html>"#;
    let pixels = draw(&gpu, markup);
    let covered = |y: u32| {
        let columns: Vec<u32> = (0..SIZE)
            .filter(|&x| pixel(&pixels, [x, y]) != [0, 0, 0, 255])
            .collect();
        (columns.first().copied(), columns.last().copied())
    };
    let rows: Vec<_> = (9..49).map(|y| (y, covered(y))).collect();
    let first = rows[0].1;
    assert!(first.0.is_some(), "the image drew nothing: {rows:?}");
    let ragged: Vec<_> = rows.iter().filter(|(_, row)| *row != first).collect();
    assert!(ragged.is_empty(), "rows not spanning {first:?}: {ragged:?}");
}
