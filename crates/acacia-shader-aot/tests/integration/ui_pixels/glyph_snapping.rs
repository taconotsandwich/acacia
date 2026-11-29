use super::{CanvasMode, SIZE, gallery, render_configured};
use acacia_ui_paint::{UiDrawList, UiOverlayDrawList};
use {
    acacia_ui_draw::ui_paint_system, acacia_ui_mount::systems::layout::ui_layout_system,
    acacia_ui_mount::systems::text::ui_text_shaping_system,
    acacia_ui_mount::systems::ui_frame_context_system,
};

fn label(gpu: &acacia_gpu::GpuDevice, y: f32, scale: f64, mode: CanvasMode) -> Vec<u8> {
    let css = format!(
        "#image {{ display: none; }} #label {{ position: absolute; left: 4px; top: 0; translate: 0px {y}px; font-size: 12px; line-height: 16px; color: white; }}"
    );
    let mut fixture = gallery::authored(&css, "<span id=\"label\">Hi</span>", false, SIZE);
    fixture
        .resource_mut::<acacia_window::WindowState>()
        .scale_factor = scale;
    ui_frame_context_system(&mut fixture);
    ui_layout_system(&mut fixture);
    ui_text_shaping_system(&mut fixture);
    ui_paint_system(&mut fixture);
    let mut list = fixture.remove_resource::<UiDrawList>().unwrap();
    assert!(!list.text_instances.is_empty());
    if matches!(mode, CanvasMode::World { .. }) {
        let layer = list.layers.open(acacia_ui_paint::UiLayerId::ROOT, 0, 0.0);
        list.layers
            .grow(layer, [0.0, 0.0, SIZE as f32, SIZE as f32]);
        list.layers.close(layer, list.batches.len());
    }
    let entries = fixture.remove_resource::<UiOverlayDrawList>().unwrap();
    let atlas = fixture
        .remove_resource::<acacia_ui_text::GlyphAtlas>()
        .unwrap();
    render_configured(
        gpu,
        list,
        acacia_gpu::TextureFormat::Rgba8Unorm,
        mode,
        |world| {
            match mode {
                CanvasMode::Overlay => world.insert_resource(entries),
                CanvasMode::Camera { .. } => {
                    let entry = &mut world
                        .resource_mut::<acacia_ui_paint::UiScreenCameraDrawList>()
                        .entries[0];
                    entry.layout_size = entries.entries[0].layout_size;
                    entry.view_count = entries.entries[0].view_count;
                }
                CanvasMode::World { .. } => {
                    world
                        .resource_mut::<acacia_ui_paint::UiWorldSpaceDrawList>()
                        .entries[0]
                        .view_count = entries.entries[0].view_count;
                }
            }
            world.insert_resource(atlas);
            world.insert_resource(acacia_window::WindowState {
                width: SIZE,
                height: SIZE,
                scale_factor: scale,
                ..Default::default()
            });
        },
    )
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
                reference
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|pixel| pixel[0] > 0),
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
            assert!(
                matches,
                "fractional origin resampled the glyphs at {scale} on {mode:?}"
            );
        }
    }
}
