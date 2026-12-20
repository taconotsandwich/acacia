use super::{CanvasMode, SIZE, render_configured};
use acacia_app::Plugin;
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
                TextRenderer {
                    text: text.into(),
                    font_size: 24.0,
                    pixels_per_unit: 32.0,
                    color: acacia_core::Color::new(1.0, 0.0, 0.0, 0.5),
                    visible,
                    ..Default::default()
                },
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
                app.world.insert_resource(ScreenSize {
                    width: SIZE * 2,
                    height: SIZE * 2,
                });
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
                TextRenderer {
                    text: "O".into(),
                    font_size: 10.0,
                    pixels_per_unit: 40.0,
                    color: acacia_core::Color::new(1.0, 1.0, 1.0, 1.0),
                    visible: true,
                    ..Default::default()
                },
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
