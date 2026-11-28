use super::{CanvasMode, SIZE, render_configured};
use acacia_app::Plugin;
use acacia_ecs::{GlobalTransform2D, World};
use acacia_gpu::TextureFormat;
use acacia_render::{CameraViewport, CameraViewportProviders, ScreenSize};
use acacia_ui_paint::UiDrawList;
use {acacia_ui::UiPlugin, acacia_ui_mount::TextRenderer};

fn text_pixels(gpu: &acacia_gpu::GpuDevice, text: &str, visible: bool, viewport: bool) -> Vec<u8> {
    render_configured(
        gpu,
        UiDrawList::new(),
        TextureFormat::Rgba8Unorm,
        CanvasMode::World {
            projection: glam::Mat4::IDENTITY,
            depth_test: false,
            depth_attachment: false,
        },
        |world| {
            let mut app = acacia_app::App::new();
            app.world = std::mem::replace(world, World::new());
            UiPlugin.build(&mut app);
            let entity = app.world.spawn();
            app.world
                .add_component(entity, GlobalTransform2D::identity());
            app.world.add_component(
                entity,
                TextRenderer {
                    text: text.into(),
                    font_size: 24.0,
                    pixels_per_unit: 32.0,
                    color: [1.0, 0.0, 0.0, 0.5],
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
            acacia_ui_mount::systems::text::ui_font_asset_sync_system(&mut app.world);
            acacia_ui::systems::ui_paint_system(&mut app.world);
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
    let painted: Vec<_> = full
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|pixel| pixel[0] > 0)
        .collect();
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
