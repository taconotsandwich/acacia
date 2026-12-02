use acacia_gpu::GpuDevice;
use acacia_rhi::TextureFormat;
use acacia_ui_paint::{
    BatchKind, ClipId, ResolvedUiImage, UiBatch, UiBorderStyle, UiDrawList, UiImagePlacement, UiImageResolveContext,
    UiImageResolvers, UiImageSource, UiOverlayDrawList, UiRectBorder, UiRectInstance, UiTextInstance,
};

use super::{CanvasMode, SIZE, assert_pixel, gallery, pixel, render, render_configured};

fn resolve_white(context: &mut UiImageResolveContext<'_>) -> Option<ResolvedUiImage> {
    if context.key() != "white.png" {
        return None;
    }
    assert!(context.upload_texture(&acacia_image::Texture {
        width: 1,
        height: 1,
        format: acacia_image::ImageFormat::Rgba8,
        data: vec![255; 4],
        mips: Vec::new(),
    }));
    Some(ResolvedUiImage {
        uv_min: [0.0; 2],
        uv_max: [1.0; 2],
        size_px: [1.0; 2],
    })
}

fn render_authored_with_white(gpu: &GpuDevice, css: &str, suffix: &str) -> Vec<u8> {
    let mut world = gallery::authored(css, suffix, false, SIZE);
    let list = world.remove_resource::<UiDrawList>().unwrap();
    let entries = world.remove_resource::<UiOverlayDrawList>().unwrap();
    render_configured(gpu, list, TextureFormat::Rgba8Unorm, CanvasMode::Overlay, |world| {
        world.insert_resource(entries);
        world.insert_resource(acacia_loader::AssetServer::new());
        let mut resolvers = UiImageResolvers::new();
        resolvers.register(resolve_white);
        world.insert_resource(resolvers);
    })
}

#[test]
fn image_corner_sdf_clips_img_and_background_image_corners() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let img_pixels = render_authored_with_white(
        &gpu,
        "#image { display: none; } #rounded { position: absolute; left: 8px; top: 8px; \
         width: 48px; height: 48px; border-radius: 16px; }",
        "<img id=\"rounded\" src=\"white.png\">",
    );
    assert_pixel(&img_pixels, [32, 32], [255, 255, 255, 255], 1);
    assert_pixel(&img_pixels, [9, 9], [0, 0, 0, 255], 1);

    let bg_pixels = render_authored_with_white(
        &gpu,
        "#image { display: none; } #box { position: absolute; left: 8px; top: 8px; \
         width: 48px; height: 48px; border-radius: 16px; background-image: url(white.png); }",
        "<div id=\"box\"></div>",
    );
    assert_pixel(&bg_pixels, [32, 32], [255, 255, 255, 255], 1);
    assert_pixel(&bg_pixels, [9, 9], [0, 0, 0, 255], 1);

    let mut list = UiDrawList::new();
    let source = UiImageSource::Asset("white.png".to_owned());
    list.image_instances.push(acacia_ui_paint::UiImageDrawInstance {
        instance: UiTextInstance {
            position: [8.0, 8.0],
            size: [48.0, 48.0],
            uv_min: [0.0; 2],
            uv_max: [1.0; 2],
            color: [1.0; 4],
        },
        placement: UiImagePlacement::Authored,
    });
    list.image_corner_radii.insert(0, [[24.0, 8.0]; 4]);
    list.batches.push(UiBatch {
        kind: BatchKind::Image,
        instance_start: 0,
        instance_count: 1,
        clip: ClipId::ROOT,
        image_source: Some(source),
        image_sampler: Default::default(),
        transform: None,
        view_slot: 0,
    });
    let elliptical = render_configured(&gpu, list, TextureFormat::Rgba8Unorm, CanvasMode::Overlay, |world| {
        world.insert_resource(acacia_loader::AssetServer::new());
        let mut resolvers = UiImageResolvers::new();
        resolvers.register(resolve_white);
        world.insert_resource(resolvers);
    });
    assert_pixel(&elliptical, [32, 32], [255, 255, 255, 255], 1);
    assert_pixel(&elliptical, [9, 9], [0, 0, 0, 255], 1);
}

#[test]
fn overflow_hidden_with_border_radius_and_rotation_clips_children() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let rounded = render_authored_with_white(
        &gpu,
        "#image { display: none; } \
         #outer { position: absolute; left: 8px; top: 8px; width: 48px; height: 48px; \
                  overflow: hidden; border-radius: 16px; } \
         #child { width: 48px; height: 48px; background-color: #ff0000; }",
        "<div id=\"outer\"><div id=\"child\"></div></div>",
    );
    assert_pixel(&rounded, [32, 32], [255, 0, 0, 255], 1);
    assert_pixel(&rounded, [9, 9], [0, 0, 0, 255], 1);

    let rotated = render_authored_with_white(
        &gpu,
        "#image { display: none; } \
         #outer { position: absolute; left: 16px; top: 16px; width: 32px; height: 32px; \
                  overflow: hidden; transform: rotate(45deg); } \
         #child { position: absolute; left: -16px; top: -16px; width: 64px; height: 64px; \
                  background-color: #00ff00; }",
        "<div id=\"outer\"><div id=\"child\"></div></div>",
    );
    assert_pixel(&rotated, [32, 32], [0, 255, 0, 255], 1);
    assert_pixel(&rotated, [32, 12], [0, 255, 0, 255], 1);
    assert_pixel(&rotated, [18, 18], [0, 0, 0, 255], 1);
}

fn render_border_rect(gpu: &GpuDevice, rect: UiRectInstance, border: Option<UiRectBorder>) -> Vec<u8> {
    let mut list = UiDrawList::new();
    list.rect_instances.push(rect);
    if let Some(border) = border {
        list.rect_borders.insert(0, border);
    }
    list.batches.push(UiBatch {
        kind: BatchKind::Rect,
        instance_start: 0,
        instance_count: 1,
        clip: ClipId::ROOT,
        image_source: None,
        image_sampler: Default::default(),
        transform: None,
        view_slot: 0,
    });
    render(gpu, list, TextureFormat::Rgba8Unorm)
}

#[test]
fn multicolor_rounded_miters_and_border_styles_render_distinct_edges() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let ring = UiRectInstance::border_ring([8.0, 8.0], [48.0, 48.0], [1.0; 4], [12.0; 4], [6.0; 4]);
    let miter = render_border_rect(
        &gpu,
        ring,
        Some(UiRectBorder::with_colors([
            [1.0, 0.0, 0.0, 1.0],
            [0.0, 1.0, 0.0, 1.0],
            [0.0, 0.0, 1.0, 1.0],
            [1.0, 1.0, 0.0, 1.0],
        ])),
    );
    assert_pixel(&miter, [32, 11], [255, 0, 0, 255], 1);
    assert_pixel(&miter, [53, 32], [0, 255, 0, 255], 1);
    assert_pixel(&miter, [32, 53], [0, 0, 255, 255], 1);
    assert_pixel(&miter, [11, 32], [255, 255, 0, 255], 1);
    assert_pixel(&miter, [32, 32], [0, 0, 0, 255], 1);
    assert_pixel(&miter, [9, 9], [0, 0, 0, 255], 1);

    let double_ring = UiRectInstance::border_ring([8.0, 8.0], [48.0, 48.0], [1.0; 4], [0.0; 4], [9.0; 4]);
    let double_px = render_border_rect(
        &gpu,
        double_ring,
        Some(UiRectBorder::with_styles([1.0; 4], [UiBorderStyle::Double; 4])),
    );
    assert_pixel(&double_px, [32, 9], [255, 255, 255, 255], 1);
    assert_pixel(&double_px, [32, 12], [0, 0, 0, 255], 1);
    assert_pixel(&double_px, [32, 15], [255, 255, 255, 255], 1);

    let dashed_ring = UiRectInstance::border_ring([8.0, 8.0], [48.0, 48.0], [1.0; 4], [8.0; 4], [4.0; 4]);
    let dashed_px = render_border_rect(
        &gpu,
        dashed_ring,
        Some(UiRectBorder::with_styles([1.0; 4], [UiBorderStyle::Dashed; 4])),
    );
    let top_row_dashed: Vec<u8> = (12..52).map(|x| pixel(&dashed_px, [x, 10])[0]).collect();
    assert!(top_row_dashed.iter().any(|&v| v > 200));
    assert!(top_row_dashed.iter().any(|&v| v < 30));

    let dotted_px = render_border_rect(
        &gpu,
        dashed_ring,
        Some(UiRectBorder::with_styles([1.0; 4], [UiBorderStyle::Dotted; 4])),
    );
    let top_row_dotted: Vec<u8> = (12..52).map(|x| pixel(&dotted_px, [x, 10])[0]).collect();
    assert!(top_row_dotted.iter().any(|&v| v > 200));
    assert!(top_row_dotted.iter().any(|&v| v < 30));
}
