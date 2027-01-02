use super::{CanvasMode, SIZE, gallery, render_configured};
use acacia_core::Vector2;
use acacia_ui_mount::engine::UICanvasDocumentHandle;
use acacia_ui_paint::{UIDrawList, UIOverlayDrawList};
use {
    acacia_ui_draw::ui_paint_system, acacia_ui_mount::systems::layout::ui_layout_system,
    acacia_ui_mount::systems::text::ui_text_shaping_system, acacia_ui_mount::systems::ui_frame_context_system,
};

fn label(gpu: &acacia_gpu::GpuDevice, y: f32, scale: f64, mode: CanvasMode) -> Vec<u8> {
    let css = format!(
        "#image {{ display: none; }} #label {{ position: absolute; left: 4px; top: 0; translate: 0px {y}px; font-size: 12px; line-height: 16px; color: white; }}"
    );
    let mut fixture = gallery::authored(&css, "<span id=\"label\">Hi</span>", false, SIZE);
    fixture.resource_mut::<acacia_window::WindowState>().scale_factor = scale;
    ui_frame_context_system(&mut fixture);
    ui_layout_system(&mut fixture);
    ui_text_shaping_system(&mut fixture);
    ui_paint_system(&mut fixture);
    let mut list = fixture.remove_resource::<UIDrawList>().unwrap();
    assert!(!list.text_instances.is_empty());
    if matches!(mode, CanvasMode::World { .. }) {
        let layer = list.layers.open(acacia_ui_paint::UILayerId::ROOT, 0, 0.0);
        list.layers.grow(layer, [0.0, 0.0, SIZE as f32, SIZE as f32]);
        list.layers.close(layer, list.batches.len());
    }
    let entries = fixture.remove_resource::<UIOverlayDrawList>().unwrap();
    let atlas = fixture.remove_resource::<acacia_text::GlyphAtlas>().unwrap();
    render_configured(gpu, list, acacia_rhi::TextureFormat::Rgba8Unorm, mode, |world| {
        match mode {
            CanvasMode::Overlay => world.insert_resource(entries),
            CanvasMode::Camera { .. } => {
                let entry = &mut world.resource_mut::<acacia_ui_paint::UIScreenCameraDrawList>().entries[0];
                entry.layout_size = entries.entries[0].layout_size;
                entry.view_count = entries.entries[0].view_count;
            }
            CanvasMode::World { .. } => {
                world.resource_mut::<acacia_ui_paint::UIWorldSpaceDrawList>().entries[0].view_count =
                    entries.entries[0].view_count;
            }
        }
        world.insert_resource(atlas);
        world.insert_resource(acacia_window::WindowState {
            width: SIZE,
            height: SIZE,
            scale_factor: scale,
            ..Default::default()
        });
    })
}

#[test]
fn fractional_label_origins_change_only_whole_pixel_rows() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for scale in [1.0, 1.25, 1.5, 2.0] {
        for mode in [
            CanvasMode::Overlay,
            CanvasMode::Camera { screen_rect: None },
            CanvasMode::World {
                projection: glam::Mat4::from_scale_rotation_translation(
                    glam::Vec3::new(scale as f32, scale as f32, 1.0),
                    glam::Quat::IDENTITY,
                    glam::Vec3::new(scale as f32 - 1.0, 1.0 - scale as f32, 0.0),
                ),
                depth_test: false,
                depth_attachment: false,
            },
        ] {
            let reference = label(&gpu, 10.0, scale, mode);
            let fractional = label(&gpu, 10.4, scale, mode);
            assert!(
                reference.as_chunks::<4>().0.iter().any(|pixel| pixel[0] > 0),
                "label must be visible on {mode:?}"
            );
            let row_bytes = SIZE as usize * 4;
            let matches = (-1i32..=1).any(|shift| {
                (1..SIZE as usize - 1).all(|row| {
                    let other = (row as i32 + shift) as usize;
                    reference[row * row_bytes..(row + 1) * row_bytes]
                        == fractional[other * row_bytes..(other + 1) * row_bytes]
                })
            });
            assert!(matches, "fractional origin resampled the glyphs at {scale} on {mode:?}");
        }
    }
}

fn render_doc(gpu: &acacia_gpu::GpuDevice, css: &str, html: &str) -> Vec<u8> {
    let mut fixture = gallery::authored(css, html, false, SIZE);
    ui_frame_context_system(&mut fixture);
    ui_layout_system(&mut fixture);
    ui_text_shaping_system(&mut fixture);
    ui_paint_system(&mut fixture);
    let list = fixture.remove_resource::<UIDrawList>().unwrap();
    assert!(!list.text_instances.is_empty());
    let entries = fixture.remove_resource::<UIOverlayDrawList>().unwrap();
    let atlas = fixture.remove_resource::<acacia_text::GlyphAtlas>().unwrap();
    render_configured(
        gpu,
        list,
        acacia_rhi::TextureFormat::Rgba8Unorm,
        CanvasMode::Overlay,
        |world| {
            world.insert_resource(entries);
            world.insert_resource(atlas);
            world.insert_resource(acacia_window::WindowState {
                width: SIZE,
                height: SIZE,
                scale_factor: 1.0,
                ..Default::default()
            });
        },
    )
}

#[test]
fn font_smoothing_none_draws_binary_nearest_pixels_and_preserves_default_smooth_text_bytes() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };

    // 1. Default text without `-webkit-font-smoothing` must render the exact same
    // pixels even when a `-webkit-font-smoothing: none` sibling shares the GlyphAtlas.
    let base_css = "#image { display: none; } \
        #smooth { position: absolute; left: 4px; top: 4px; font-size: 18px; line-height: 22px; color: white; }";
    let alone = render_doc(&gpu, base_css, "<span id=\"smooth\">Oo</span>");
    let shared_css = format!(
        "{base_css} #pixel {{ position: absolute; left: 4px; top: 36px; font-size: 18px; line-height: 22px; \
        color: white; -webkit-font-smoothing: none; }}"
    );
    let shared = render_doc(
        &gpu,
        &shared_css,
        "<span id=\"smooth\">Oo</span><span id=\"pixel\">Oo</span>",
    );
    let top_half_bytes = (SIZE as usize) * 32 * 4;
    assert_eq!(
        &alone[..top_half_bytes],
        &shared[..top_half_bytes],
        "default smooth text must draw byte-for-byte identical pixels alongside pixel-font text"
    );
    assert!(
        alone[..top_half_bytes]
            .as_chunks::<4>()
            .0
            .iter()
            .any(|px| px[0] > 0 && px[0] < 255),
        "default smooth curved glyphs must draw antialiased edge pixels"
    );

    // 2. `-webkit-font-smoothing: none` must draw strictly binary (0 or 255) pixels,
    // including under 4x magnification (nearest sampler) and fractional x translation.
    let magnified_pixel = render_doc(
        &gpu,
        "#image { display: none; } #p { position: absolute; left: 2px; top: 2px; font-size: 12px; line-height: 14px; \
        color: white; -webkit-font-smoothing: none; transform-origin: 0px 0px; transform: scale(4); }",
        "<span id=\"p\">O</span>",
    );
    let chunks = magnified_pixel.as_chunks::<4>().0;
    assert!(
        chunks.contains(&[255, 255, 255, 255]),
        "magnified pixel-font glyph must paint white pixels"
    );
    assert!(
        chunks
            .iter()
            .all(|px| *px == [0, 0, 0, 255] || *px == [255, 255, 255, 255]),
        "4x magnified pixel-font glyph must sample nearest with strictly binary 0/255 output"
    );

    let aligned_x = render_doc(
        &gpu,
        "#image { display: none; } #p { position: absolute; left: 8px; top: 8px; translate: 0px 0px; \
        font-size: 14px; line-height: 18px; color: white; -webkit-font-smoothing: none; }",
        "<span id=\"p\">Hi</span>",
    );
    let subpixel_x = render_doc(
        &gpu,
        "#image { display: none; } #p { position: absolute; left: 8px; top: 8px; translate: 0.35px 0px; \
        font-size: 14px; line-height: 18px; color: white; -webkit-font-smoothing: none; }",
        "<span id=\"p\">Hi</span>",
    );
    assert_eq!(
        aligned_x, subpixel_x,
        "sub-half-pixel horizontal offset on pixel-font text must snap to the same physical columns"
    );

    // 3. `subpixel-antialiased` is accepted and draws identically to `antialiased`.
    let antialiased = render_doc(
        &gpu,
        "#image { display: none; } #s { position: absolute; left: 4px; top: 4px; font-size: 18px; line-height: 22px; \
        color: white; -webkit-font-smoothing: antialiased; }",
        "<span id=\"s\">Oo</span>",
    );
    let subpixel_antialiased = render_doc(
        &gpu,
        "#image { display: none; } #s { position: absolute; left: 4px; top: 4px; font-size: 18px; line-height: 22px; \
        color: white; -webkit-font-smoothing: subpixel-antialiased; }",
        "<span id=\"s\">Oo</span>",
    );
    assert_eq!(antialiased, subpixel_antialiased);

    // 4. At a size where each glyph's advance is an exact whole number of device
    // pixels (JetBrainsMono 20px: 600 / 1000 * 20 = 12px advance), all inter-letter
    // gaps remain equal even from a fractional layout origin.
    let exact_size_run = render_doc(
        &gpu,
        "#image { display: none; } #p { position: absolute; left: 4.35px; top: 8px; \
        font-size: 20px; line-height: 24px; color: white; -webkit-font-smoothing: none; }",
        "<span id=\"p\">IIII</span>",
    );
    let lit_col = |x: u32| -> bool { (0..SIZE).any(|y| exact_size_run[((y * SIZE + x) * 4) as usize] == 255) };
    let mut spans: Vec<(u32, u32)> = Vec::new();
    let mut x = 0;
    while x < SIZE {
        if lit_col(x) {
            let start = x;
            while x < SIZE && lit_col(x) {
                x += 1;
            }
            spans.push((start, x));
        } else {
            x += 1;
        }
    }
    assert_eq!(spans.len(), 4, "expected 4 distinct 'I' glyph spans, got {spans:?}");
    let gaps: Vec<u32> = spans.windows(2).map(|w| w[1].0 - w[0].1).collect();
    assert_eq!(
        gaps,
        vec![gaps[0]; 3],
        "at an exact whole-pixel advance size, all inter-letter gaps must be equal: {gaps:?}"
    );
}

fn render_2x_canvas_text(
    gpu: &acacia_gpu::GpuDevice,
    scale_mode: acacia_ui_mount::CanvasScaleMode,
    integer_scale: bool,
    html: &str,
) -> Vec<u8> {
    let manifest = acacia_ui_compiler::assemble_authoring_manifest(&[]).unwrap();
    let markup = format!(
        "<!DOCTYPE html><html><head><style>\n\
         html, body {{ margin: 0; padding: 0; width: 100%; height: 100%; }}\n\
         #smooth {{ position: absolute; left: 2px; top: 1px; font-size: 12px; line-height: 14px; color: white; }}\n\
         #pixel {{ position: absolute; left: 2px; top: 17px; font-size: 10px; line-height: 12px; \
         color: white; -webkit-font-smoothing: none; }}\n\
         </style></head><body>{html}</body></html>"
    );
    let compiled = acacia_ui_compiler::compile_ui_document("hidpi-mixed-text.html", &markup, &manifest).unwrap();
    let document = acacia_loader::Handle::<acacia_node::NodeAsset>::new(acacia_core::AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&document));
    assert!(acacia_loader::engine::handle_set_loaded(&document, compiled));

    let mut world = acacia_ecs::World::new();
    world.register_event::<acacia_loader::AssetEvent>();
    world.register_component::<acacia_ui_mount::UICanvas>("UICanvas");
    world.insert_resource(acacia_window::WindowState {
        width: SIZE,
        height: SIZE,
        scale_factor: 2.0,
        ..Default::default()
    });
    world.insert_resource(acacia_ui_mount::systems::UIFrameContext::default());
    world.insert_resource(acacia_ui_mount::UIDocumentStore::new());
    world.insert_resource(acacia_text::FontSystem::new());
    world.insert_resource(acacia_text::GlyphAtlas::new());
    world.insert_resource(UIDrawList::new());
    world.insert_resource(UIOverlayDrawList::new());
    world.insert_resource(acacia_ui_paint::UIScreenCameraDrawList::new());
    world.insert_resource(acacia_ui_paint::UIWorldSpaceDrawList::new());

    let entity = world.spawn();
    world.add_component(
        entity,
        acacia_ui_mount::UICanvas::default()
            .with_document_id_handle(document)
            .with_mode(acacia_ui_mount::RenderMode::ScreenSpaceOverlay)
            .with_scale_mode(scale_mode)
            .with_reference_resolution(Vector2::new(32.0, 32.0))
            .with_integer_scale(integer_scale)
            .with_depth_test(false),
    );
    acacia_ui_mount::systems::canvas_sync::ui_canvas_sync_system(&mut world);
    ui_frame_context_system(&mut world);
    acacia_ui_mount::systems::style::ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    ui_text_shaping_system(&mut world);
    ui_paint_system(&mut world);

    let list = world.remove_resource::<UIDrawList>().unwrap();
    let entries = world.remove_resource::<UIOverlayDrawList>().unwrap();
    let atlas = world.remove_resource::<acacia_text::GlyphAtlas>().unwrap();
    render_configured(
        gpu,
        list,
        acacia_rhi::TextureFormat::Rgba8Unorm,
        CanvasMode::Overlay,
        |world| {
            world.insert_resource(entries);
            world.insert_resource(atlas);
            world.insert_resource(acacia_window::WindowState {
                width: SIZE,
                height: SIZE,
                scale_factor: 2.0,
                ..Default::default()
            });
        },
    )
}

#[test]
fn integer_scaled_canvas_at_2x_hidpi_keeps_smooth_text_sharp_and_pixel_text_binary() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };

    let baseline_smooth = render_2x_canvas_text(
        &gpu,
        acacia_ui_mount::CanvasScaleMode::ConstantPixelSize,
        false,
        "<span id=\"smooth\">O</span>",
    );
    let mixed_integer = render_2x_canvas_text(
        &gpu,
        acacia_ui_mount::CanvasScaleMode::ScaleWithScreenSize,
        true,
        "<span id=\"smooth\">O</span><span id=\"pixel\">O</span>",
    );

    let half_bytes = (SIZE as usize) * 32 * 4;
    assert_eq!(
        &baseline_smooth[..half_bytes],
        &mixed_integer[..half_bytes],
        "smooth text on a 2x HiDPI integer-scaled canvas must keep full 2x window_scale rasterization"
    );
    assert!(
        mixed_integer[..half_bytes]
            .as_chunks::<4>()
            .0
            .iter()
            .any(|px| px[0] > 0 && px[0] < 255),
        "smooth text on the 2x HiDPI integer-scaled canvas must retain anti-aliased coverage"
    );

    let bottom = mixed_integer[half_bytes..].as_chunks::<4>().0;
    assert!(
        bottom.contains(&[255, 255, 255, 255]),
        "pixel-font text on the 2x integer-scaled canvas must paint lit pixels"
    );
    assert!(
        bottom
            .iter()
            .all(|px| *px == [0, 0, 0, 255] || *px == [255, 255, 255, 255]),
        "pixel-font text on the 2x integer-scaled canvas must stay strictly binary"
    );

    let mut first_lit = None;
    'find_origin: for y in 32..SIZE {
        for x in 0..SIZE {
            if super::pixel(&mixed_integer, [x, y]) == [255, 255, 255, 255] {
                first_lit = Some((x % 2, y % 2));
                break 'find_origin;
            }
        }
    }
    let (ox, oy) = first_lit.expect("expected at least one lit pixel in the bottom half");
    let mut py = 32 + oy;
    while py + 1 < SIZE {
        let mut px = ox;
        while px + 1 < SIZE {
            let p00 = super::pixel(&mixed_integer, [px, py]);
            let p10 = super::pixel(&mixed_integer, [px + 1, py]);
            let p01 = super::pixel(&mixed_integer, [px, py + 1]);
            let p11 = super::pixel(&mixed_integer, [px + 1, py + 1]);
            assert!(
                p00 == p10 && p00 == p01 && p00 == p11,
                "1:1 virtual-pixel glyph magnified by k=2 must form uniform 2x2 physical blocks at [{px}, {py}]: \
                 {p00:?} {p10:?} {p01:?} {p11:?}"
            );
            px += 2;
        }
        py += 2;
    }
}
