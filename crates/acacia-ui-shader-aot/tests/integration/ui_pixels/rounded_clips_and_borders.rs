use acacia_gpu::GpuDevice;
use acacia_rhi::TextureFormat;
use acacia_ui_paint::{
    BatchKind, ClipId, ResolvedUIImage, UIBatch, UIBorderStyle, UIDrawList, UIImagePlacement, UIImageResolveContext,
    UIImageResolvers, UIImageSource, UIOverlayDrawList, UIRectBorder, UIRectInstance, UITextInstance,
};

use super::{CanvasMode, SIZE, assert_pixel, gallery, pixel, render, render_configured};

fn nine_slice_frame_rgba() -> Vec<u8> {
    (0..36)
        .flat_map(|i| {
            let (x, y) = (i % 6, i / 6);
            if x == 0 || x == 5 || y == 0 || y == 5 {
                [255, 0, 0, 255]
            } else if x == 1 || x == 4 || y == 1 || y == 4 {
                [0, 255, 0, 255]
            } else {
                [0, 0, 255, 255]
            }
        })
        .collect()
}

fn resolve_white(context: &mut UIImageResolveContext<'_>) -> Option<ResolvedUIImage> {
    let (width, height, data) = match context.key() {
        "white.png" => (1, 1, vec![255; 4]),
        "half.png" => (
            4,
            2,
            [[255, 255, 255, 255], [255, 255, 255, 255], [0, 0, 0, 0], [0, 0, 0, 0]]
                .concat()
                .repeat(2),
        ),
        "nine_slice_frame.png" => (6, 6, nine_slice_frame_rgba()),
        _ => return None,
    };
    assert!(context.upload_texture(&acacia_image::engine::texture_new(
        width,
        height,
        acacia_image::ImageFormat::Rgba8,
        data,
        Vec::new()
    )));
    Some(ResolvedUIImage {
        uv_min: [0.0; 2],
        uv_max: [1.0; 2],
        size_px: [width as f32, height as f32],
    })
}

fn render_authored_with_white(gpu: &GpuDevice, css: &str, suffix: &str) -> Vec<u8> {
    let mut world = gallery::authored(css, suffix, false, SIZE);
    let list = world.remove_resource::<UIDrawList>().unwrap();
    let entries = world.remove_resource::<UIOverlayDrawList>().unwrap();
    render_configured(gpu, list, TextureFormat::Rgba8Unorm, CanvasMode::Overlay, |world| {
        world.insert_resource(entries);
        world.insert_resource(acacia_loader::AssetServer::new());
        let mut resolvers = UIImageResolvers::new();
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

    let mut list = UIDrawList::new();
    let source = UIImageSource::Key("white.png".to_owned());
    list.image_instances.push(acacia_ui_paint::UIImageDrawInstance {
        instance: UITextInstance {
            position: [8.0, 8.0],
            size: [48.0, 48.0],
            uv_min: [0.0; 2],
            uv_max: [1.0; 2],
            color: [1.0; 4],
        },
        placement: UIImagePlacement::Authored,
    });
    list.image_corner_radii.insert(0, [[24.0, 8.0]; 4]);
    list.batches.push(UIBatch {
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
        let mut resolvers = UIImageResolvers::new();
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

fn render_border_rect(gpu: &GpuDevice, rect: UIRectInstance, border: Option<UIRectBorder>) -> Vec<u8> {
    let mut list = UIDrawList::new();
    list.rect_instances.push(rect);
    if let Some(border) = border {
        list.rect_borders.insert(0, border);
    }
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
    render(gpu, list, TextureFormat::Rgba8Unorm)
}

#[test]
fn multicolor_rounded_miters_and_border_styles_render_distinct_edges() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let ring = UIRectInstance::border_ring([8.0, 8.0], [48.0, 48.0], [1.0; 4], [12.0; 4], [6.0; 4]);
    let miter = render_border_rect(
        &gpu,
        ring,
        Some(UIRectBorder::with_colors([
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

    let double_ring = UIRectInstance::border_ring([8.0, 8.0], [48.0, 48.0], [1.0; 4], [0.0; 4], [9.0; 4]);
    let double_px = render_border_rect(
        &gpu,
        double_ring,
        Some(UIRectBorder::with_styles([1.0; 4], [UIBorderStyle::Double; 4])),
    );
    assert_pixel(&double_px, [32, 9], [255, 255, 255, 255], 1);
    assert_pixel(&double_px, [32, 12], [0, 0, 0, 255], 1);
    assert_pixel(&double_px, [32, 15], [255, 255, 255, 255], 1);

    let dashed_ring = UIRectInstance::border_ring([8.0, 8.0], [48.0, 48.0], [1.0; 4], [8.0; 4], [4.0; 4]);
    let dashed_px = render_border_rect(
        &gpu,
        dashed_ring,
        Some(UIRectBorder::with_styles([1.0; 4], [UIBorderStyle::Dashed; 4])),
    );
    let top_row_dashed: Vec<u8> = (12..52).map(|x| pixel(&dashed_px, [x, 10])[0]).collect();
    assert!(top_row_dashed.iter().any(|&v| v > 200));
    assert!(top_row_dashed.iter().any(|&v| v < 30));

    let dotted_px = render_border_rect(
        &gpu,
        dashed_ring,
        Some(UIRectBorder::with_styles([1.0; 4], [UIBorderStyle::Dotted; 4])),
    );
    let top_row_dotted: Vec<u8> = (12..52).map(|x| pixel(&dotted_px, [x, 10])[0]).collect();
    assert!(top_row_dotted.iter().any(|&v| v > 200));
    assert!(top_row_dotted.iter().any(|&v| v < 30));
}

#[test]
fn rounded_padding_box_overflow_and_transformed_clip_path_pixels_match_hit_test() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let overflow_css = "#image { display: none; } \
        #outer { position: absolute; left: 8px; top: 8px; width: 32px; height: 24px; \
                 border-width: 8px; border-style: solid; border-color: #0000ff; \
                 border-radius: 20px / 14px; overflow: hidden; } \
        #child { width: 48px; height: 40px; background-color: #ff0000; }";
    let overflow_px =
        render_authored_with_white(&gpu, overflow_css, "<div id=\"outer\"><div id=\"child\"></div></div>");
    assert_pixel(&overflow_px, [12, 28], [0, 0, 255, 255], 1);
    assert_pixel(&overflow_px, [32, 28], [255, 0, 0, 255], 1);
    assert_pixel(&overflow_px, [16, 16], [0, 0, 255, 255], 2);
    assert_pixel(&overflow_px, [9, 9], [0, 0, 0, 255], 1);

    let clip_css = "#image { display: none; } \
        #clip { position: absolute; left: 16px; top: 16px; width: 32px; height: 32px; \
                background-color: #00ff00; \
                clip-path: polygon(50% 0%, 100% 50%, 50% 100%, 0% 50%); \
                transform: matrix3d(1, 0, 0, 0, 0.5, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1); }";
    let clip_body = "<div id=\"clip\"></div>";
    let clip_px = render_authored_with_white(&gpu, clip_css, clip_body);
    assert_pixel(&clip_px, [32, 32], [0, 255, 0, 255], 1);
    assert_pixel(&clip_px, [24, 20], [0, 255, 0, 255], 1);
    assert_pixel(&clip_px, [40, 20], [0, 0, 0, 255], 1);

    let world = gallery::authored(clip_css, clip_body, false, SIZE);
    let store = world.resource::<acacia_ui_mount::UIDocumentStore>();
    let (_, clip_idx) = store.iter().next().expect("mounted canvas");
    let clip_id = clip_idx
        .element_handle(&world, "clip")
        .and_then(|h| clip_idx.resolve(&world, h).ok());
    assert_eq!(
        acacia_ui_mount::systems::hit_test_canvas_at(&world, clip_idx, [24.5, 20.5]),
        clip_id
    );
    assert_ne!(
        acacia_ui_mount::systems::hit_test_canvas_at(&world, clip_idx, [40.5, 20.5]),
        clip_id
    );
}

#[test]
fn css_mask_origin_clip_size_position_repeat_and_transform_pixels() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let placed_px = render_authored_with_white(
        &gpu,
        "#image { display: none; } \
         #masked { position: absolute; left: 0; top: 0; width: 32px; height: 32px; \
                   padding: 8px; border-width: 8px; border-style: solid; border-color: #0000ff; \
                   background-color: #ff0000; mask-image: url(half.png); \
                   mask-origin: content-box; mask-clip: padding-box; \
                   mask-size: 16px 16px; mask-position: center; mask-repeat: no-repeat; }",
        "<div id=\"masked\"></div>",
    );
    assert_pixel(&placed_px, [26, 32], [255, 0, 0, 255], 1);
    assert_pixel(&placed_px, [38, 32], [0, 0, 0, 255], 1);
    assert_pixel(&placed_px, [12, 32], [0, 0, 0, 255], 1);
    assert_pixel(&placed_px, [4, 32], [0, 0, 0, 255], 1);

    let rotated_px = render_authored_with_white(
        &gpu,
        "#image { display: none; } \
         #rot { position: absolute; left: 16px; top: 16px; width: 32px; height: 32px; \
                background-color: #00ff00; opacity: 0.5; transform: rotate(90deg); \
                mask-image: url(half.png); mask-size: 16px 16px; \
                mask-position: center; mask-repeat: no-repeat; }",
        "<div id=\"rot\"></div>",
    );
    assert!(pixel(&rotated_px, [32, 27])[1] > 100);
    assert_eq!(pixel(&rotated_px, [32, 37])[1], 0);

    let unclipped_px = render_authored_with_white(
        &gpu,
        "#image { display: none; } \
         #host { position: absolute; left: 24px; top: 24px; width: 16px; height: 16px; \
                 mask-image: url(white.png); mask-clip: no-clip; \
                 mask-size: 8px 8px; mask-repeat: repeat; } \
         #overflower { position: absolute; left: -18px; top: 0; width: 52px; height: 16px; \
                       background-color: #ff0000; }",
        "<div id=\"host\"><div id=\"overflower\"></div></div>",
    );
    assert_pixel(&unclipped_px, [10, 32], [255, 0, 0, 255], 1);
}

#[test]
fn fractional_nine_slice_border_image_snaps_onto_whole_device_pixels() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let one_x = render_authored_with_white(
        &gpu,
        "#image { display: none; } \
         #linear { position: absolute; left: 8.6px; top: 12.6px; width: 20px; height: 16px; \
                   border-image: url(nine_slice_frame.png) 2 fill / 2px stretch; } \
         #pixel { position: absolute; left: 8.5px; top: 36.5px; width: 20px; height: 16px; \
                  border-image: url(nine_slice_frame.png) 2 fill / 4px stretch; \
                  image-rendering: pixelated; }",
        "<div id=\"linear\"></div><div id=\"pixel\"></div>",
    );
    assert_pixel(&one_x, [8, 20], [0, 0, 0, 255], 1);
    assert_pixel(&one_x, [9, 20], [255, 0, 0, 255], 1);
    assert_pixel(&one_x, [10, 20], [0, 255, 0, 255], 1);
    assert_pixel(&one_x, [18, 20], [0, 0, 255, 255], 1);
    assert_pixel(&one_x, [27, 20], [0, 255, 0, 255], 1);
    assert_pixel(&one_x, [28, 20], [255, 0, 0, 255], 1);
    assert_pixel(&one_x, [29, 20], [0, 0, 0, 255], 1);

    assert_pixel(&one_x, [8, 44], [0, 0, 0, 255], 1);
    assert_pixel(&one_x, [9, 44], [255, 0, 0, 255], 1);
    assert_pixel(&one_x, [10, 44], [255, 0, 0, 255], 1);
    assert_pixel(&one_x, [11, 44], [0, 255, 0, 255], 1);
    assert_pixel(&one_x, [12, 44], [0, 255, 0, 255], 1);
    assert_pixel(&one_x, [18, 44], [0, 0, 255, 255], 1);
    assert_pixel(&one_x, [25, 44], [0, 255, 0, 255], 1);
    assert_pixel(&one_x, [26, 44], [0, 255, 0, 255], 1);
    assert_pixel(&one_x, [27, 44], [255, 0, 0, 255], 1);
    assert_pixel(&one_x, [28, 44], [255, 0, 0, 255], 1);
    assert_pixel(&one_x, [29, 44], [0, 0, 0, 255], 1);

    let mut two_x_world = gallery::authored(
        "#image { display: none; } \
         #hidpi { position: absolute; left: 4.3px; top: 6.3px; width: 10px; height: 8px; \
                  border-image: url(nine_slice_frame.png) 2 fill / 1px stretch; }",
        "<div id=\"hidpi\"></div>",
        false,
        SIZE / 2,
    );
    let list = two_x_world.remove_resource::<UIDrawList>().unwrap();
    let mut entries = two_x_world.remove_resource::<UIOverlayDrawList>().unwrap();
    entries.entries[0].layout_size = [(SIZE / 2) as f32; 2];
    let two_x = render_configured(&gpu, list, TextureFormat::Rgba8Unorm, CanvasMode::Overlay, |world| {
        world.insert_resource(acacia_window::WindowState {
            width: SIZE,
            height: SIZE,
            scale_factor: 2.0,
            ..Default::default()
        });
        world.insert_resource(entries);
        world.insert_resource(acacia_loader::AssetServer::new());
        let mut resolvers = UIImageResolvers::new();
        resolvers.register(resolve_white);
        world.insert_resource(resolvers);
    });
    assert_pixel(&two_x, [8, 20], [0, 0, 0, 255], 1);
    assert_pixel(&two_x, [9, 20], [255, 0, 0, 255], 1);
    assert_pixel(&two_x, [10, 20], [0, 255, 0, 255], 1);
    assert_pixel(&two_x, [18, 20], [0, 0, 255, 255], 1);
    assert_pixel(&two_x, [27, 20], [0, 255, 0, 255], 1);
    assert_pixel(&two_x, [28, 20], [255, 0, 0, 255], 1);
    assert_pixel(&two_x, [29, 20], [0, 0, 0, 255], 1);
}
