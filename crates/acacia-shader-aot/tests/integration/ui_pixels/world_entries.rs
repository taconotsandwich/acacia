use super::{CanvasMode, SIZE, render_configured};
use acacia_app::Plugin;
use acacia_ecs::{GlobalTransform2D, World};
use acacia_gpu::{GpuDevice, TextureFormat};
use acacia_ui_mount::canvas::{CanvasScaleMode, CanvasScreenMatchMode, RenderMode};
use acacia_ui_paint::{UiDrawList, UiWorldSpaceDrawList};
use acacia_window::{PRIMARY_WINDOW_ID, WindowState};
use {
    acacia_ui::UiPlugin,
    acacia_ui_mount::{TextRenderer, UiDocumentStore},
};
use {
    acacia_ui_draw::ui_paint_system, acacia_ui_mount::systems::canvas_sync::UICanvasBuildConfig,
    acacia_ui_mount::systems::canvas_sync::build_canvas_state_from_doc,
    acacia_ui_mount::systems::layout::ui_layout_system,
    acacia_ui_mount::systems::style::ui_style_resolution_system,
    acacia_ui_mount::systems::text::ui_text_shaping_system,
    acacia_ui_mount::systems::ui_frame_context_system,
};

fn draw(gpu: &GpuDevice, shared_entity: bool, empty_canvas: bool, text_first: bool) -> Vec<u8> {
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
            app.world.insert_resource(WindowState {
                width: SIZE,
                height: SIZE,
                scale_factor: 1.0,
                ..Default::default()
            });
            let text = app.world.spawn();
            app.world.add_component(text, GlobalTransform2D::identity());
            app.world.add_component(
                text,
                TextRenderer {
                    text: "HI".into(),
                    font_size: 24.0,
                    pixels_per_unit: 32.0,
                    sorting_order: if text_first { -1 } else { 1 },
                    color: [0.0, 1.0, 0.0, 0.5],
                    ..Default::default()
                },
            );
            let canvas = if shared_entity {
                text
            } else {
                let entity = app.world.spawn();
                app.world
                    .add_component(entity, GlobalTransform2D::identity());
                entity
            };
            let manifest = acacia_ui_compiler::assemble_authoring_manifest(&[]).unwrap();
            let effect = if empty_canvas {
                "backdrop-filter: contrast(0%);"
            } else {
                "background-color: rgba(255, 0, 0, 0.5); filter: opacity(50%);"
            };
            let html = format!(
                r#"<html><head><style>
html, body {{ margin: 0; padding: 0; width: 100%; height: 100%; }}
div {{ position: absolute; left: 8px; top: 8px; width: 48px; height: 48px; {effect} }}
</style></head><body><div></div></body></html>"#
            );
            let compiled =
                acacia_ui_compiler::compile_ui_document("world-entry.html", &html, &manifest)
                    .unwrap();
            let state = build_canvas_state_from_doc(
                &compiled,
                None,
                UICanvasBuildConfig {
                    mode: RenderMode::WorldSpace,
                    scale_mode: CanvasScaleMode::ConstantPixelSize,
                    target_window: PRIMARY_WINDOW_ID,
                    sort_order: 0,
                    target_camera: None,
                    world_placement: Some(canvas),
                    reference_resolution: [SIZE as f32; 2],
                    screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
                    match_width_or_height: 0.5,
                    pixels_per_unit: 32.0,
                    world_size: [2.0; 2],
                    depth_test: false,
                    face_camera: false,
                },
            );
            app.world
                .resource_mut::<UiDocumentStore>()
                .insert(canvas, state);
            ui_frame_context_system(&mut app.world);
            ui_style_resolution_system(&mut app.world);
            ui_layout_system(&mut app.world);
            ui_text_shaping_system(&mut app.world);
            ui_paint_system(&mut app.world);
            let entries = app.world.resource::<UiWorldSpaceDrawList>();
            assert_eq!(entries.entries.len(), 2);
            if empty_canvas {
                let canvas_entry = entries
                    .entries
                    .iter()
                    .find(|entry| entry.sort_order == 0)
                    .unwrap();
                assert_eq!(
                    canvas_entry.batch_count, 0,
                    "the fixture must have an empty layer span"
                );
                let list = app.world.resource::<UiDrawList>();
                let canvases: Vec<_> = entries
                    .entries
                    .iter()
                    .map(|entry| (entry.clone(), acacia_ui_paint::UiPixelGrid::CANVAS))
                    .collect();
                let plans = acacia_ui_paint::layer::ui_layer_plans(&list, &canvases, 2, 8192);
                assert!(!plans.is_empty());
                assert!(
                    plans.iter().all(|plan| plan.canvas == canvas_entry.id()),
                    "empty layers must belong to the canvas even when same-entity text sorts first"
                );
            }
            drop(entries);
            *world = app.world;
        },
    )
}

#[test]
fn text_and_filtered_world_canvas_on_one_entity_draw_once_each() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let separate = draw(&gpu, false, false, false);
    let shared = draw(&gpu, true, false, false);
    assert!(
        separate
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel[0] > 50)
    );
    assert!(
        separate
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel[1] > 100)
    );
    assert!(
        separate
            .as_chunks::<4>()
            .0
            .iter()
            .all(|pixel| pixel[0] <= 65 && pixel[1] <= 129)
    );
    assert_eq!(
        shared, separate,
        "sharing a node must preserve layer order and alpha"
    );
}

#[test]
fn empty_world_canvas_layers_stay_with_their_entry_in_both_sort_orders() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for text_first in [false, true] {
        let separate = draw(&gpu, false, true, text_first);
        let shared = draw(&gpu, true, true, text_first);
        assert!(
            separate
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| pixel[1] > 100)
        );
        assert_eq!(
            shared, separate,
            "empty same-node layers changed pixels at text_first={text_first}"
        );
    }
}
