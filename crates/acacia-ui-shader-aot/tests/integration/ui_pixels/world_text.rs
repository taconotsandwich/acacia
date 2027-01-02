use super::{CanvasMode, SIZE, render_configured};
use acacia_app::Plugin;
use acacia_core::engine::EntityBits;
use acacia_core::engine::ToScript;
use acacia_ecs::{World, WorldTransform2D};
use acacia_render::{
    CameraViewport, CameraViewportProviders, RenderCorePlugin, ScreenSize, TextRenderer, WorldTextDrawList,
    font_asset_sync_system, world_text_prepare_system,
};
use acacia_rhi::TextureFormat;
use acacia_ui_paint::UIDrawList;

fn text_pixels(gpu: &acacia_gpu::GpuDevice, text: &str, visible: bool, viewport: bool) -> Vec<u8> {
    render_configured(
        gpu,
        UIDrawList::new(),
        TextureFormat::Rgba8Unorm,
        CanvasMode::World {
            projection: glam::Mat4::IDENTITY,
            depth_test: false,
            depth_attachment: false,
        },
        |world| {
            let mut app = acacia_app::App::new();
            app.world = std::mem::replace(world, World::new());
            RenderCorePlugin.build(&mut app);
            let entity = app.world.spawn();
            app.world.add_component(entity, WorldTransform2D::identity());
            app.world.add_component(
                entity,
                TextRenderer::default()
                    .with_text(text)
                    .with_font_size(24.0)
                    .unwrap()
                    .with_pixels_per_unit(32.0)
                    .unwrap()
                    .with_color(acacia_core::Color::new(1.0, 0.0, 0.0, 0.5))
                    .with_visible(visible),
            );
            if viewport {
                let mut providers = CameraViewportProviders::new();
                providers.register_viewport_provider(|_, viewports| {
                    viewports.insert(
                        acacia_core::Entity::new(100, 1),
                        CameraViewport {
                            x: 0.5,
                            y: 0.0,
                            width: 0.5,
                            height: 1.0,
                        },
                    );
                });
                app.world.insert_resource(providers);
                // Deliberately differ from the attachment: its physical extent owns clipping.
                app.world.insert_resource(ScreenSize::new(SIZE * 2, SIZE * 2));
            }
            font_asset_sync_system(&mut app.world);
            world_text_prepare_system(&mut app.world);
            *world = app.world;
        },
    )
}

#[test]
fn standalone_world_text_renders_without_html_or_depth_and_obeys_visibility_and_viewport() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let empty = text_pixels(&gpu, "", true, false);
    let hidden = text_pixels(&gpu, "120", false, false);
    assert_eq!(empty, hidden);
    let full = text_pixels(&gpu, "120", true, false);
    let painted: Vec<_> = full.as_chunks::<4>().0.iter().filter(|pixel| pixel[0] > 0).collect();
    assert!(
        painted.len() > 100,
        "standalone TextRenderer must reach real GPU pixels"
    );
    assert!(
        painted
            .iter()
            .all(|pixel| pixel[0] <= 129 && pixel[1] == 0 && pixel[2] == 0),
        "glyph color and alpha must reach the world pass"
    );
    let clipped = text_pixels(&gpu, "120", true, true);
    let mut count = 0;
    for (index, pixel) in clipped.as_chunks::<4>().0.iter().enumerate() {
        if pixel[0] > 0 {
            count += 1;
            assert!(
                index % SIZE as usize >= (SIZE / 2) as usize,
                "world UI escaped the active camera viewport"
            );
        }
    }
    assert!(count > 20, "text must remain visible in a partial viewport");
}

#[test]
fn scaled_world_text_renderer_renders_crisp_sdf_glyphs() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut sdf_count = 0usize;
    let pixels = render_configured(
        &gpu,
        UIDrawList::new(),
        TextureFormat::Rgba8Unorm,
        CanvasMode::World {
            // Zoomed 4x camera view over a 10px TextRenderer glyph so upscaled bitmap
            // would blur widely without SDF contour evaluation.
            projection: glam::Mat4::from_scale(glam::Vec3::new(4.0, 4.0, 1.0)),
            depth_test: false,
            depth_attachment: false,
        },
        |world| {
            let mut app = acacia_app::App::new();
            app.world = std::mem::replace(world, World::new());
            RenderCorePlugin.build(&mut app);
            let entity = app.world.spawn();
            app.world.add_component(entity, WorldTransform2D::identity());
            app.world.add_component(
                entity,
                TextRenderer::default()
                    .with_text("O")
                    .with_font_size(10.0)
                    .unwrap()
                    .with_pixels_per_unit(40.0)
                    .unwrap()
                    .with_color(acacia_core::Color::new(1.0, 1.0, 1.0, 1.0))
                    .with_visible(true),
            );
            font_asset_sync_system(&mut app.world);
            world_text_prepare_system(&mut app.world);
            sdf_count = app
                .world
                .resource::<WorldTextDrawList>()
                .instances
                .iter()
                .filter(|inst| inst.sdf_params[0] > 0.0)
                .count();
            *world = app.world;
        },
    );
    assert!(sdf_count > 0, "world-space TextRenderer must emit SDF glyph ranges");
    let texels = pixels.as_chunks::<4>().0;
    let solid = texels
        .iter()
        .filter(|px| px[0] >= 250 && px[1] >= 250 && px[2] >= 250)
        .count();
    let mid_grey = texels.iter().filter(|px| px[0] >= 20 && px[0] <= 235).count();
    assert!(
        solid > 80,
        "zoomed world TextRenderer must produce solid stems: {solid}"
    );
    assert!(
        mid_grey < solid,
        "SDF anti-aliasing must keep the edge band ({mid_grey}) narrower than the solid glyph ({solid})"
    );
}

#[test]
fn pixel_mode_world_text_draws_binary_texels_and_snaps_across_fractional_translations() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let draw_at = |offset: glam::Vec2, zoom: f32, mode: acacia_text::GlyphRasterMode| -> (Vec<u8>, Vec<[f32; 2]>) {
        let mut positions = Vec::new();
        let pixels = render_configured(
            &gpu,
            UIDrawList::new(),
            TextureFormat::Rgba8Unorm,
            CanvasMode::World {
                projection: glam::Mat4::from_scale(glam::Vec3::new(zoom, zoom, 1.0)),
                depth_test: false,
                depth_attachment: false,
            },
            |world| {
                let mut app = acacia_app::App::new();
                app.world = std::mem::replace(world, World::new());
                RenderCorePlugin.build(&mut app);
                let entity = app.world.spawn();
                let transform = WorldTransform2D::identity()
                    .combined_with_local(&acacia_ecs::Transform2D::identity().with_local_position(offset.to_script()));
                app.world.add_component(entity, transform);
                app.world.add_component(
                    entity,
                    TextRenderer::default()
                        .with_text("HI")
                        .with_font_size(12.0)
                        .unwrap()
                        .with_pixels_per_unit((SIZE / 2) as f32)
                        .unwrap()
                        .with_color(acacia_core::Color::WHITE)
                        .with_raster_mode(mode),
                );
                font_asset_sync_system(&mut app.world);
                world_text_prepare_system(&mut app.world);
                positions = app
                    .world
                    .resource::<WorldTextDrawList>()
                    .instances
                    .iter()
                    .map(|inst| inst.position)
                    .collect();
                *world = app.world;
            },
        );
        (pixels, positions)
    };

    let (sdf_before, _) = draw_at(glam::Vec2::ZERO, 2.0, acacia_text::GlyphRasterMode::Sdf);
    let (one_x, _) = draw_at(glam::Vec2::ZERO, 1.0, acacia_text::GlyphRasterMode::Pixel);
    let (base, positions) = draw_at(glam::Vec2::ZERO, 2.0, acacia_text::GlyphRasterMode::Pixel);
    let (sdf_after, _) = draw_at(glam::Vec2::ZERO, 2.0, acacia_text::GlyphRasterMode::Sdf);
    assert_eq!(
        sdf_before, sdf_after,
        "pixel-mode world text must not alter SDF rendering"
    );

    assert_eq!(positions.len(), 2, "two glyph quads expected for 'HI'");
    for pos in &positions {
        assert_eq!(pos[0], pos[0].round(), "pixel glyph X must be integer: {pos:?}");
        assert_eq!(pos[1], pos[1].round(), "pixel glyph Y must be integer: {pos:?}");
    }

    let lit_1x = one_x.as_chunks::<4>().0.iter().filter(|px| px[0] == 255).count();
    let texels = base.as_chunks::<4>().0;
    let mut lit_2x = 0usize;
    for px in texels {
        assert!(
            (px[0] == 0 && px[1] == 0 && px[2] == 0) || (px[0] == 255 && px[1] == 255 && px[2] == 255),
            "pixel-mode world text must produce strictly binary coverage without grey fringes, got {px:?}"
        );
        if px[0] == 255 {
            lit_2x += 1;
        }
    }
    assert!(
        lit_1x >= 20,
        "1x pixel-mode world text must light glyph pixels, got {lit_1x}"
    );
    assert_eq!(
        lit_2x,
        lit_1x * 4,
        "2x nearest-magnified pixel-mode texels must light exact 2x2 pixel blocks ({lit_1x} -> {lit_2x})"
    );

    // Two sub-target-pixel world translations within the same target pixel cell
    // (1 target pixel at 2x projection over SIZE px = 1 / SIZE world units) draw
    // identical pixels, and stepping by 1 target pixel shifts the image by 1 column.
    let pixel_world = 1.0 / (SIZE as f32);
    let (near_plus, _) = draw_at(
        glam::Vec2::new(0.2 * pixel_world, -0.15 * pixel_world),
        2.0,
        acacia_text::GlyphRasterMode::Pixel,
    );
    let (near_minus, _) = draw_at(
        glam::Vec2::new(-0.2 * pixel_world, 0.2 * pixel_world),
        2.0,
        acacia_text::GlyphRasterMode::Pixel,
    );
    assert_eq!(
        base, near_plus,
        "sub-pixel world drift must snap to the same target pixel"
    );
    assert_eq!(
        base, near_minus,
        "sub-pixel world drift must snap to the same target pixel"
    );

    let (stepped, _) = draw_at(
        glam::Vec2::new(pixel_world, 0.0),
        2.0,
        acacia_text::GlyphRasterMode::Pixel,
    );
    let stepped_texels = stepped.as_chunks::<4>().0;
    for y in 0..(SIZE as usize) {
        for x in 1..(SIZE as usize) {
            assert_eq!(
                stepped_texels[y * (SIZE as usize) + x],
                texels[y * (SIZE as usize) + (x - 1)],
                "1-pixel world step must shift every glyph column rigidly by +1 at ({x}, {y})"
            );
        }
    }
}
