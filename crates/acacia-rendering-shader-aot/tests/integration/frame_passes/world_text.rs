//! GPU readback contract for standalone world-space `TextRenderer` rendering
//! in `acacia-render` with zero `acacia-ui` crates in the world or graph.

use std::sync::Arc;

use acacia_app::App;
use acacia_core::Color;
use acacia_ecs::WorldTransform2D;
use acacia_gpu::api::TexelCopyTextureInfo;
use acacia_gpu::{BindGroupStore, BufferPool, BufferStore, PipelineCache, SamplerCache, TexturePool, TextureStore};
use acacia_render::shader_registry::VARIANT_SETS;
use acacia_render::{
    AcaciaWorldTextFeature, CurrentRenderView, FRAME_TARGET_GRAPH_OUTPUT, RenderCorePlugin, RenderTargetSettings,
    RenderViewSpace, TextRenderer, engine::RhiRenderGraph, font_asset_sync_system, world_text_gpu_upload_system,
    world_text_prepare_system,
};
use acacia_rhi::{
    BufferDataLayout, Extent3d, Origin3d, TextureAspect, TextureDescriptor, TextureDimension, TextureFormat,
    TextureUsages,
};
use acacia_shader::ShaderVariantCache;
use acacia_shader_aot::build_shader_library;
use acacia_shader_test_support::shader_backend;
use glam::{Mat4, Quat};

const SIZE: u32 = 128;

fn render_standalone_world_text(text: &str, visible: bool, format: TextureFormat) -> Option<Vec<u8>> {
    let gpu = acacia_gpu::test_helpers::try_init_gpu()?;
    let shaders = Arc::new(
        build_shader_library(&[("acacia-render", VARIANT_SETS)], &[shader_backend(&gpu)])
            .expect("build acacia-render shaders"),
    );

    let mut app = App::new();
    app.add_resource(gpu.clone());
    app.add_resource(ShaderVariantCache::new(shaders));
    app.add_plugin(RenderCorePlugin);
    app.add_resource(RenderTargetSettings {
        ldr_format: format,
        ..RenderTargetSettings::default()
    });
    app.add_resource(CurrentRenderView::new(
        None,
        RenderViewSpace::World2D,
        Mat4::IDENTITY,
        Quat::IDENTITY,
        None,
    ));

    let entity = app.world.spawn();
    app.world.add_component(entity, WorldTransform2D::identity());
    app.world.add_component(
        entity,
        TextRenderer::default()
            .with_text(text)
            .with_font_size(28.0)
            .unwrap()
            .with_pixels_per_unit(32.0)
            .unwrap()
            .with_color(Color::new(1.0, 0.0, 0.0, 0.5))
            .with_visible(visible),
    );

    font_asset_sync_system(&mut app.world);
    world_text_prepare_system(&mut app.world);
    world_text_gpu_upload_system(&mut app.world);

    let mut textures = TextureStore::new();
    let target = textures.create(
        &gpu,
        &TextureDescriptor::new(
            Extent3d {
                width: SIZE,
                height: SIZE,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            format,
            TextureUsages::RENDER_ATTACHMENT
                | TextureUsages::COPY_SRC
                | TextureUsages::COPY_DST
                | TextureUsages::TEXTURE_BINDING,
        )
        .with_label("world_text_standalone_target"),
    );
    let black = [0u8, 0, 0, 255].repeat((SIZE * SIZE) as usize);
    gpu.write_texture(
        TexelCopyTextureInfo {
            texture: textures.texture(target).unwrap(),
            mip_level: 0,
            origin: Origin3d::default(),
            aspect: TextureAspect::All,
        },
        &black,
        BufferDataLayout {
            offset: 0,
            bytes_per_row: Some(SIZE * 4),
            rows_per_image: Some(SIZE),
        },
        Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
    )
    .unwrap();

    let mut graph = RhiRenderGraph::new(SIZE, SIZE);
    graph.import_texture(FRAME_TARGET_GRAPH_OUTPUT, target);
    acacia_render::engine::run_feature_passes(
        &AcaciaWorldTextFeature::new(FRAME_TARGET_GRAPH_OUTPUT, false),
        &mut graph,
        &app.world,
    );
    graph.set_output(FRAME_TARGET_GRAPH_OUTPUT);

    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = BufferPool::new();
    let pipelines = PipelineCache::new();
    let bind_groups = BindGroupStore::new();
    let samplers = SamplerCache::new();
    graph
        .execute_with_world(
            &gpu,
            &mut pool,
            &mut buffer_pool,
            &mut textures,
            &mut buffers,
            &pipelines,
            &bind_groups,
            &samplers,
            &app.world,
        )
        .expect("execute standalone world text render graph");

    Some(pollster::block_on(acacia_gpu::read_texture_rgba8(
        &gpu,
        textures.texture(target).unwrap(),
        SIZE,
        SIZE,
    )))
}

#[test]
fn standalone_world_text_renders_without_ui_package_on_unorm_and_srgb_targets() {
    for format in [TextureFormat::Rgba8Unorm, TextureFormat::Rgba8UnormSrgb] {
        let Some(empty) = render_standalone_world_text("", true, format) else {
            return;
        };
        let hidden = render_standalone_world_text("AB", false, format).unwrap();
        assert_eq!(empty, hidden, "hidden text must draw nothing for {format:?}");

        let painted = render_standalone_world_text("AB", true, format).unwrap();
        let lit: Vec<_> = painted.as_chunks::<4>().0.iter().filter(|pixel| pixel[0] > 0).collect();
        assert!(
            lit.len() > 80,
            "standalone TextRenderer without acacia-ui must produce glyph pixels for {format:?}, got {}",
            lit.len()
        );
        assert!(
            lit.iter().all(|pixel| pixel[1] == 0 && pixel[2] == 0),
            "red world text must only light the red channel for {format:?}"
        );
    }
}
