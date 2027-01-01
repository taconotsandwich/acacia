use super::{CanvasMode, SIZE, render_configured};
use acacia_app::{Plugin, SortLayer, SortOrder};
use acacia_ecs::{World, WorldTransform2D};
use acacia_gpu::GpuDevice;
use acacia_render::{RenderCorePlugin, TextRenderer, font_asset_sync_system, world_text_prepare_system};
use acacia_rhi::TextureFormat;
use acacia_text::GlyphAtlas;
use acacia_ui_mount::canvas::{CanvasScaleMode, CanvasScreenMatchMode, RenderMode};
use acacia_ui_paint::UIDrawList;
use acacia_window::{PRIMARY_WINDOW_ID, WindowState};
use {acacia_ui::UIPlugin, acacia_ui_mount::UIDocumentStore};
use {
    acacia_ui_draw::ui_paint_system, acacia_ui_mount::systems::canvas_sync::UICanvasBuildConfig,
    acacia_ui_mount::systems::canvas_sync::build_canvas_state_from_doc,
    acacia_ui_mount::systems::layout::ui_layout_system, acacia_ui_mount::systems::style::ui_style_resolution_system,
    acacia_ui_mount::systems::text::ui_text_shaping_system, acacia_ui_mount::systems::ui_frame_context_system,
};

fn draw(gpu: &GpuDevice, growth_frames: usize) -> Vec<u8> {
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
            UIPlugin.build(&mut app);
            app.world.insert_resource(WindowState {
                width: SIZE,
                height: SIZE,
                scale_factor: 1.0,
                ..Default::default()
            });
            let canvas = app.world.spawn();
            app.world.add_component(canvas, WorldTransform2D::identity());
            let manifest = acacia_ui_compiler::assemble_authoring_manifest(&[]).unwrap();
            let compiled = acacia_ui_compiler::compile_ui_document(
                "atlas-growth.html",
                r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#panel, #label { display: flex; position: absolute; top: 4px;
         width: 28px; height: 28px; color: rgb(255, 0, 0); font-size: 18px; }
#panel { left: 4px; }
#label { left: 32px; }
#panel::before { content: "Hi"; }
</style></head><body><div id="panel"><div></div></div><div id="label">Ag</div></body></html>"#,
                &manifest,
            )
            .unwrap();
            let state = build_canvas_state_from_doc(
                &mut app.world,
                canvas,
                &compiled,
                None,
                UICanvasBuildConfig {
                    mode: RenderMode::WorldSpace,
                    scale_mode: CanvasScaleMode::ConstantPixelSize,
                    target_window: PRIMARY_WINDOW_ID,
                    sort_layer: SortLayer::new(1),
                    sort_order: SortOrder::new(0),
                    target_camera: None,
                    world_placement: Some(canvas),
                    reference_resolution: [SIZE as f32; 2],
                    screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
                    match_width_or_height: 0.5,
                    pixels_per_unit: 32.0,
                    world_size: [2.0; 2],
                    depth_test: false,
                    face_camera: false,
                    clock: acacia_core::ClockId::GAME,
                },
            );
            app.world.resource_mut::<UIDocumentStore>().insert(canvas, state);
            let label = app.world.spawn();
            app.world.add_component(label, WorldTransform2D::identity());
            app.world.add_component(
                label,
                TextRenderer::default()
                    .with_text("42")
                    .with_font_size(24.0)
                    .unwrap()
                    .with_pixels_per_unit(32.0)
                    .unwrap()
                    .with_color(acacia_core::Color::new(0.0, 1.0, 0.0, 1.0))
                    .with_sort_layer(SortLayer::new(1))
                    .with_sort_order(SortOrder::new(1)),
            );
            font_asset_sync_system(&mut app.world);
            ui_frame_context_system(&mut app.world);
            ui_style_resolution_system(&mut app.world);
            ui_layout_system(&mut app.world);
            ui_text_shaping_system(&mut app.world);
            world_text_prepare_system(&mut app.world);
            ui_paint_system(&mut app.world);
            assert_eq!(
                app.world
                    .resource::<UIDrawList>()
                    .text_instances
                    .iter()
                    .filter(|glyph| glyph.color[0] > 0.5)
                    .count(),
                4,
                "both the generated prefix and authored DOM label must paint"
            );
            let initial_width = app.world.resource::<GlyphAtlas>().width();

            if growth_frames > 0 {
                let growth = app.world.spawn();
                app.world.add_component(growth, WorldTransform2D::identity());
                let distinct_glyphs: String = ('\u{0021}'..='\u{04FF}').filter(|ch| !ch.is_control()).collect();
                app.world.add_component(
                    growth,
                    TextRenderer::default()
                        .with_text(distinct_glyphs)
                        .with_font_size(384.0)
                        .unwrap()
                        .with_pixels_per_unit(32.0)
                        .unwrap()
                        .with_color(acacia_core::Color::new(0.0, 0.0, 0.0, 0.0)),
                );
                for _ in 0..growth_frames {
                    ui_text_shaping_system(&mut app.world);
                    world_text_prepare_system(&mut app.world);
                    ui_paint_system(&mut app.world);
                }
                assert!(
                    app.world.resource::<GlyphAtlas>().width() > initial_width,
                    "world labels must force atlas growth after DOM geometry was cached"
                );
            }
            *world = app.world;
        },
    )
}

#[test]
fn atlas_growth_preserves_dom_generated_and_world_text_pixels_on_current_and_cached_frames() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let baseline = draw(&gpu, 0);
    assert!(
        baseline
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|pixel| pixel[0] > 100)
            .count()
            > 30,
        "the DOM and generated text must paint visible red pixels"
    );
    assert!(
        baseline
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|pixel| pixel[1] > 100)
            .count()
            > 30,
        "the world label must paint visible green pixels"
    );
    for frames in [1, 2] {
        let actual = draw(&gpu, frames);
        let changed: Vec<_> = baseline
            .as_chunks::<4>()
            .0
            .iter()
            .zip(actual.as_chunks::<4>().0)
            .enumerate()
            .filter(|(_, (before, after))| before.iter().zip(*after).any(|(a, b)| a.abs_diff(*b) > 1))
            .map(|(index, (before, after))| (index % SIZE as usize, index / SIZE as usize, before, after))
            .collect();
        assert!(
            baseline
                .iter()
                .zip(&actual)
                .all(|(before, after)| before.abs_diff(*after) <= 1),
            "atlas repacking changed {} pixels on frame {frames}: {:?}",
            changed.len(),
            &changed[..changed.len().min(16)]
        );
    }
}
