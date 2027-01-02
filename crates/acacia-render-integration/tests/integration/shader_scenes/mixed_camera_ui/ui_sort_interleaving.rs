use acacia_tilemap::engine::tilemap2d::Tilemap2DHandles;
use acacia_ui_mount::engine::UICanvasDocumentHandle;
use std::sync::Arc;

use acacia_app::{App, FrameExecution, SortLayer, SortOrder};
use acacia_core::{AssetId, ClockId, Rect, Vector2, Vector2Int};
use acacia_ecs::Entity;
use acacia_ecs::transform2d::WorldTransform2D;
use acacia_gpu::{GpuDevice, TextureStore};
use acacia_loader::{AssetServer, Handle};
use acacia_render::{
    AcaciaRenderer, CameraClearMode, FRAME_TARGET_GRAPH_OUTPUT, FrameTarget, FrameTargetKind, RenderTargetSettings,
    ScreenSize, SortLayers, TextRenderer, engine::RhiRenderGraph,
};
use acacia_render2d::{AcaciaSpritesFeature, Camera2D, PixelsPerUnit};
use acacia_rhi::TextureFormat;
use acacia_shader::ShaderVariantCache;
use acacia_shader_aot::build_shader_library;
use acacia_shader_test_support::{SIZE, loaded, shader_backend, texture};
use acacia_tilemap::{TileCell2D, TileData2D, TileDef2D, Tilemap2D, TilemapPlugin2D};
use acacia_ui::UIPlugin;
use acacia_ui_mount::canvas::{CanvasScaleMode, CanvasScreenMatchMode, RenderMode, UICanvas};
use acacia_window::{PRIMARY_WINDOW_ID, WindowState};
use glam::Vec2;

use super::super::render2d_frame::{add_render2d_plugins, atlas};

fn spawn_sorted_sprite(
    app: &mut App,
    gpu: &GpuDevice,
    color: [u8; 4],
    world_size: f32,
    sort_layer: SortLayer,
    order: i16,
) -> Entity {
    let tex_atlas = atlas(app, gpu, color);
    let sprite = loaded(acacia_render2d::engine::sprite_from_atlas(
        tex_atlas,
        Rect::from_min_max(Vector2::ZERO, Vector2::splat(SIZE as f32)),
        Vec2::splat(0.5),
        1.0,
    ));
    let entity = app.world.spawn();
    app.world.add_component(
        entity,
        acacia_render2d::engine::sprite_renderer_from_handle(sprite)
            .with_sort_layer(sort_layer)
            .with_sort_order(SortOrder::new(order)),
    );
    app.world.add_component(
        entity,
        acacia_ecs::Transform2D::identity()
            .with_local_position(Vector2::ZERO)
            .with_local_rotation(0.0)
            .with_local_scale(Vector2::splat(world_size / SIZE as f32))
            .to_world(),
    );
    entity
}

fn spawn_sorted_tilemap(
    app: &mut App,
    gpu: &GpuDevice,
    color: [u8; 4],
    sort_layer: SortLayer,
    sort_order: i16,
) -> Entity {
    let tileset_atlas = atlas(app, gpu, color);
    let tileset = loaded(acacia_tilemap::engine::tilemap2d::new_tileset_2d(
        tileset_atlas,
        glam::UVec2::splat(SIZE),
        vec![TileDef2D::from_rect(Rect::from_min_max(
            Vector2::ZERO,
            Vector2::splat(SIZE as f32),
        ))],
    ));
    let mut tilemap = Tilemap2D::default()
        .with_tileset_handle(tileset)
        .with_tile_data_handle(Handle::<TileData2D>::new(AssetId::new()))
        .with_sort_layer(sort_layer)
        .with_sort_order(SortOrder::new(sort_order));
    tilemap.set_tile(Vector2Int::ZERO, TileCell2D::new(0)).unwrap();
    let entity = app.world.spawn();
    app.world.add_component(entity, tilemap);
    app.world.add_component(
        entity,
        acacia_ecs::Transform2D::identity()
            .with_local_position(Vector2::splat(-32.0))
            .to_world(),
    );
    entity
}

fn pixel(pixels: &[u8], x: u32, y: u32) -> [u8; 4] {
    let start = ((y * SIZE + x) * 4) as usize;
    pixels[start..start + 4].try_into().unwrap()
}

fn close(actual: [u8; 4], expected: [u8; 4]) -> bool {
    actual.iter().zip(expected).all(|(a, b)| a.abs_diff(b) <= 2)
}

#[test]
fn tilemap_sprite_world_canvas_and_text_renderer_interleave_by_project_sort_layers() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let shaders = Arc::new(
        build_shader_library(
            &[
                ("acacia-render", acacia_render::shader_registry::SHARED_VARIANT_SETS),
                ("acacia-ui-paint", acacia_ui_paint::shader_registry::VARIANT_SETS),
                (
                    "acacia-render2d",
                    acacia_render2d::pipeline::shader_variants::RENDER2D_SHADER_VARIANTS,
                ),
                ("acacia-tilemap", acacia_tilemap::TILEMAP_SHADER_VARIANTS),
            ],
            &[shader_backend(&gpu)],
        )
        .expect("compile 2D + tilemap + UI shaders"),
    );

    let format = TextureFormat::Rgba8UnormSrgb;
    let mut app = App::new();
    let sort_layers = SortLayers(vec!["Background".into(), "Gameplay".into(), "Overlay".into()]);
    app.add_resource(sort_layers.clone());
    app.add_resource(gpu.clone());
    app.add_resource(TextureStore::new());
    app.add_resource(ShaderVariantCache::new(shaders));
    app.add_resource(RenderTargetSettings {
        ldr_format: format,
        ..Default::default()
    });
    app.add_resource(AcaciaRenderer::new());
    app.add_resource(ScreenSize::new(SIZE, SIZE));
    app.add_resource(PixelsPerUnit::new(1.0));
    app.add_resource(WindowState {
        width: SIZE,
        height: SIZE,
        scale_factor: 1.0,
        ..Default::default()
    });

    app.add_plugin(acacia_render::RenderCorePlugin);
    add_render2d_plugins(&mut app);
    app.add_plugin(TilemapPlugin2D);
    app.add_plugin(UIPlugin);

    let bg = sort_layers.lookup_or_warn("Background");
    let mid = sort_layers.lookup_or_warn("Gameplay");
    let fg = sort_layers.lookup_or_warn("Overlay");
    assert_eq!((bg, mid, fg), (SortLayer::new(0), SortLayer::new(1), SortLayer::new(2)));

    let camera = app.world.spawn();
    app.world.add_component(
        camera,
        Camera2D::default()
            .with_viewport(acacia_render::CameraViewport::FULL)
            .expect("valid viewport")
            .with_clear_mode(CameraClearMode::SolidColor)
            .with_clear_color(acacia_core::Color::BLACK),
    );
    app.world.add_component(camera, WorldTransform2D::default());

    // 1. Tilemap2D at ("Background", 100): 64x64 solid red.
    spawn_sorted_tilemap(&mut app, &gpu, [255, 0, 0, 255], bg, 100);
    // 2. Blue sprite at ("Gameplay", -10): 48x48 centered.
    spawn_sorted_sprite(&mut app, &gpu, [0, 0, 255, 255], 48.0, mid, -10);
    // 4. Yellow sprite at ("Gameplay", 10): 16x16 centered.
    spawn_sorted_sprite(&mut app, &gpu, [255, 255, 0, 255], 16.0, mid, 10);

    // 3. World-space UICanvas at ("Gameplay", 0): 32x32 green centered between blue & yellow sprites.
    let manifest = acacia_ui_compiler::assemble_authoring_manifest(&[]).unwrap();
    let doc = acacia_ui_compiler::compile_ui_document(
        "world-sort.html",
        r#"<!DOCTYPE html><html><head><style>
            html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
            div { width: 100%; height: 100%; background-color: rgb(0, 255, 0); }
        </style></head><body><div></div></body></html>"#,
        &manifest,
    )
    .unwrap();
    let doc_bytes = acacia_node::binary::write::write_binary(acacia_node::engine::node_asset_file(&doc)).unwrap();
    let doc_handle = app
        .world
        .resource::<AssetServer>()
        .load_from_bytes::<acacia_node::NodeAsset>(AssetId::new(), &doc_bytes);
    let ui_placement = app.world.spawn();
    app.world.add_component(ui_placement, WorldTransform2D::default());
    let ui_entity = app.world.spawn();
    app.world.add_component(
        ui_entity,
        UICanvas::default()
            .with_document_id_handle(doc_handle)
            .with_mode(RenderMode::WorldSpace)
            .with_scale_mode(CanvasScaleMode::ConstantPixelSize)
            .with_target_window(PRIMARY_WINDOW_ID)
            .with_sort_layer(mid)
            .with_sort_order(SortOrder::new(0))
            .with_world_placement(Some(acacia_ui_mount::engine::world_placement_from_entity_unchecked(
                ui_placement,
            )))
            .with_reference_resolution(Vector2::new(32.0, 32.0))
            .with_screen_match_mode(CanvasScreenMatchMode::MatchWidthOrHeight)
            .with_match_width_or_height(0.5)
            .with_pixels_per_unit(1.0)
            .with_world_size(Vector2::new(32.0, 32.0))
            .with_depth_test(false)
            .with_face_camera(false)
            .with_clock(Some(ClockId::GAME)),
    );

    // 5. World-space TextRenderer at ("Overlay", -5): white "HH" over the yellow sprite.
    let text_entity = app.world.spawn();
    app.world.add_component(text_entity, WorldTransform2D::default());
    app.world.add_component(
        text_entity,
        TextRenderer::default()
            .with_text("HH")
            .with_font_size(16.0)
            .unwrap()
            .with_pixels_per_unit(1.0)
            .unwrap()
            .with_sort_layer(fg)
            .with_sort_order(SortOrder::new(-5))
            .with_color(acacia_core::Color::WHITE),
    );

    let output = texture(&gpu, &mut app.world.resource_mut::<TextureStore>(), format);
    app.world.insert_resource(FrameTarget::imported(
        FrameTargetKind::Swapchain,
        output,
        SIZE,
        SIZE,
        format,
    ));

    let render_and_read = |app: &mut App| -> Vec<u8> {
        app.run_frame(FrameExecution::UpdateOnly);
        app.run_frame(FrameExecution::RenderOnly);
        acacia_render::world_text_gpu_upload_system(&mut app.world);
        acacia_ui_paint::ui_gpu_upload_system(&mut app.world);
        let mut graph = RhiRenderGraph::new(SIZE, SIZE);
        graph.import_texture(FRAME_TARGET_GRAPH_OUTPUT, output);
        acacia_render::engine::run_feature_passes(&AcaciaSpritesFeature::default(), &mut graph, &app.world);
        graph.set_output(FRAME_TARGET_GRAPH_OUTPUT);
        let mut textures = app.world.remove_resource::<TextureStore>().unwrap();
        graph
            .execute_with_world(
                &gpu,
                &mut acacia_gpu::TexturePool::new(),
                &mut acacia_gpu::BufferPool::new(),
                &mut textures,
                &mut acacia_gpu::BufferStore::new(),
                &acacia_gpu::PipelineCache::new(),
                &acacia_gpu::BindGroupStore::new(),
                &acacia_gpu::SamplerCache::new(),
                &app.world,
            )
            .expect("execute interleaved 2D + Tilemap + World UI pass");
        let pixels = pollster::block_on(acacia_gpu::read_texture_rgba8(
            &gpu,
            textures.texture(output).unwrap(),
            SIZE,
            SIZE,
        ));
        app.world.insert_resource(textures);
        pixels
    };

    // Frame 1: Red Tilemap < Blue Sprite < Green UICanvas < Yellow Sprite < White TextRenderer.
    let frame1 = render_and_read(&mut app);
    assert!(
        close(pixel(&frame1, 4, 4), [255, 0, 0, 255]),
        "tilemap ring: {:?}",
        pixel(&frame1, 4, 4)
    );
    assert!(
        close(pixel(&frame1, 12, 12), [0, 0, 255, 255]),
        "blue sprite ring: {:?}",
        pixel(&frame1, 12, 12)
    );
    assert!(
        close(pixel(&frame1, 20, 20), [0, 255, 0, 255]),
        "green ui canvas ring: {:?}",
        pixel(&frame1, 20, 20)
    );
    let has_yellow_center = (24..40).any(|y| (24..40).any(|x| close(pixel(&frame1, x, y), [255, 255, 0, 255])));
    let has_white_glyph = (24..40).any(|y| (24..40).any(|x| close(pixel(&frame1, x, y), [255, 255, 255, 255])));
    assert!(has_yellow_center, "yellow sprite should show in center");
    assert!(has_white_glyph, "white TextRenderer should draw over yellow sprite");

    // Frame 2: Move UICanvas to ("Overlay", 5), above both Yellow Sprite and TextRenderer.
    {
        let mut canvas = app.world.get_component_mut::<UICanvas>(ui_entity).unwrap();
        canvas.set_sort_layer(fg);
        canvas.set_sort_order(SortOrder::new(5));
    }
    let frame2 = render_and_read(&mut app);
    assert!(close(pixel(&frame2, 12, 12), [0, 0, 255, 255]));
    assert!(
        close(pixel(&frame2, 32, 32), [0, 255, 0, 255]),
        "promoted green UICanvas must occlude yellow sprite & text: {:?}",
        pixel(&frame2, 32, 32)
    );
    let all_green_in_center = (24..40).all(|y| (24..40).all(|x| close(pixel(&frame2, x, y), [0, 255, 0, 255])));
    assert!(
        all_green_in_center,
        "promoted green UICanvas must cover center completely"
    );

    // Frame 3: Return UICanvas to ("Gameplay", 0) and push TextRenderer behind yellow sprite ("Gameplay", 5).
    {
        let mut canvas = app.world.get_component_mut::<UICanvas>(ui_entity).unwrap();
        canvas.set_sort_layer(mid);
        canvas.set_sort_order(SortOrder::new(0));
        let mut text = app.world.get_component_mut::<TextRenderer>(text_entity).unwrap();
        text.set_sort_layer(mid);
        text.set_sort_order(SortOrder::new(5));
    }
    let frame3 = render_and_read(&mut app);
    let all_yellow_in_core = (26..38).all(|y| (26..38).all(|x| close(pixel(&frame3, x, y), [255, 255, 0, 255])));
    assert!(
        all_yellow_in_core,
        "yellow sprite at (1, 10) must occlude TextRenderer at (1, 5)"
    );
}
