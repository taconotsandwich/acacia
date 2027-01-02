use acacia_core::engine::EntityBits;
use std::sync::{Arc, OnceLock};

use acacia_app::{SortLayer, SortOrder};
use acacia_core::ShaderBackend;
use acacia_ecs::World;
use acacia_gpu::GpuDevice;
use acacia_render::engine::RhiRenderGraph;
use acacia_render::{RenderTargetSettings, ScreenSize};
use acacia_rhi::TextureFormat;
use acacia_shader::{ShaderLibrary, ShaderVariantCache};
use acacia_shader_aot::build_shader_library;
use acacia_ui_paint::batch::{BatchKind, UIBatch, UICanvasDrawEntry};
use acacia_ui_paint::clip::ClipId;
use acacia_ui_paint::{UIDrawList, UIEffect, UIGpuBuffers, UILayerId, UIRectInstance};

pub const SIZE: u32 = 64;
mod atlas_growth;
mod backdrop;
mod blend;
mod canvas_lifecycle;
mod canvas_scale;
mod colors;
mod custom_material;
mod drop_shadow;
mod gallery;
mod glyph_alpha;
mod glyph_snapping;
mod gradients;
mod image_mips;
mod modes;
mod multi_window;
mod render_textures;
mod resize;
mod retained_collections;
mod rounded_clips_and_borders;
mod shadows;
mod small_images;
mod streaming;
mod target_formats;
mod text_paint;
mod texture_sources;
mod transform3d;
mod world_entries;
mod world_text;
pub use modes::CanvasMode;

fn shaders(gpu: &GpuDevice) -> Arc<ShaderLibrary> {
    static WGPU: OnceLock<Arc<ShaderLibrary>> = OnceLock::new();
    static METAL: OnceLock<Arc<ShaderLibrary>> = OnceLock::new();
    static VULKAN: OnceLock<Arc<ShaderLibrary>> = OnceLock::new();
    let (cache, backend) = match gpu.backend().id {
        acacia_rhi::BackendId::WGPU => (&WGPU, ShaderBackend::Wgpu),
        acacia_rhi::BackendId::METAL => (&METAL, ShaderBackend::Metal),
        acacia_rhi::BackendId::VULKAN => (&VULKAN, ShaderBackend::Ash),
        backend => panic!("unsupported UI gallery backend: {backend:?}"),
    };
    Arc::clone(cache.get_or_init(|| {
        Arc::new(
            build_shader_library(
                &[
                    ("acacia-render", acacia_render::shader_registry::SHARED_VARIANT_SETS),
                    ("acacia-ui-paint", acacia_ui_paint::shader_registry::VARIANT_SETS),
                ],
                &[backend],
            )
            .expect("compile production UI shader packages"),
        )
    }))
}

pub fn scene(effects: &[Vec<UIEffect>]) -> UIDrawList {
    let mut list = UIDrawList::new();
    list.rect_instances
        .push(UIRectInstance::solid([16.0, 16.0], [24.0, 24.0], [1.0, 0.0, 0.0, 1.0]));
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
    let mut parent = UILayerId::ROOT;
    let mut layers = Vec::new();
    for effect in effects {
        let layer = list.layers.open(parent, 0, 6.0);
        list.layers.set_chain(layer, effect.clone());
        layers.push(layer);
        parent = layer;
    }
    if parent != UILayerId::ROOT {
        list.layers.grow(parent, [16.0, 16.0, 24.0, 24.0]);
    }
    for layer in layers.into_iter().rev() {
        list.layers.close(layer, 1);
    }
    list
}

pub fn render(gpu: &GpuDevice, list: UIDrawList, format: TextureFormat) -> Vec<u8> {
    render_in(gpu, list, format, CanvasMode::Overlay)
}

pub fn render_in(gpu: &GpuDevice, list: UIDrawList, format: TextureFormat, mode: CanvasMode) -> Vec<u8> {
    render_configured(gpu, list, format, mode, |_| {})
}

fn render_configured(
    gpu: &GpuDevice,
    list: UIDrawList,
    format: TextureFormat,
    mode: CanvasMode,
    configure: impl FnOnce(&mut World),
) -> Vec<u8> {
    let (world, feature) = configured_world(gpu, list, format, mode, configure);
    render_prepared(gpu, &world, feature.as_ref(), format, mode, [SIZE; 2])
}

fn configured_world(
    gpu: &GpuDevice,
    list: UIDrawList,
    format: TextureFormat,
    mode: CanvasMode,
    configure: impl FnOnce(&mut World),
) -> (World, Box<dyn acacia_render::engine::NativeRenderFeature>) {
    let mut world = World::new();
    world.insert_resource(gpu.clone());
    world.insert_resource(ShaderVariantCache::new(shaders(gpu)));
    world.insert_resource(RenderTargetSettings {
        ldr_format: format,
        ..Default::default()
    });
    world.insert_resource(ScreenSize::new(SIZE, SIZE));
    world.insert_resource(acacia_text::GlyphAtlas::new());
    world.insert_resource(UIGpuBuffers::new());
    let feature = modes::prepare(
        &mut world,
        UICanvasDrawEntry {
            entity: acacia_core::Entity::new(0, 1),
            target_window: acacia_window::PRIMARY_WINDOW_ID,
            sort_layer: SortLayer::new(1),
            sort_order: SortOrder::new(0),
            target_camera: None,
            world_placement: None,
            view_index: 0,
            view_count: 1,
            layout_size: [SIZE as f32; 2],
            screen_rect: None,
            pixels_per_unit: 1.0,
            world_size: [0.0; 2],
            depth_test: false,
            face_camera: false,
            batch_start: 0,
            batch_count: list.batches.len(),
        },
        mode,
    );
    world.insert_resource(list);
    configure(&mut world);
    acacia_render::world_text_gpu_upload_system(&mut world);
    acacia_ui_paint::ui_gpu_upload_system(&mut world);
    assert!(world.get_resource::<acacia_ui_paint::UIPipelines>().is_some());
    if !world.resource::<UIDrawList>().batches.is_empty() {
        assert!(world.resource::<UIGpuBuffers>().frame().view_buffer.is_some());
    }
    (world, feature)
}

fn render_prepared(
    gpu: &GpuDevice,
    world: &World,
    feature: &dyn acacia_render::engine::NativeRenderFeature,
    format: TextureFormat,
    mode: CanvasMode,
    [width, height]: [u32; 2],
) -> Vec<u8> {
    let mut textures = acacia_gpu::TextureStore::new();
    let mut buffers = acacia_gpu::BufferStore::new();
    let mut pool = acacia_gpu::TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = acacia_gpu::PipelineCache::new();
    let bind_groups = acacia_gpu::BindGroupStore::new();
    let samplers = acacia_gpu::SamplerCache::new();
    let output = textures.create(
        gpu,
        &acacia_rhi::TextureDescriptor::new(
            acacia_rhi::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            acacia_rhi::TextureDimension::D2,
            format,
            acacia_rhi::TextureUsages::RENDER_ATTACHMENT
                | acacia_rhi::TextureUsages::COPY_SRC
                | acacia_rhi::TextureUsages::TEXTURE_BINDING,
        )
        .with_label("ui_pixel_output"),
    );
    let mut graph = RhiRenderGraph::new(width, height);
    graph.import_texture("ldr", output);
    let depth_attachment = !matches!(
        mode,
        CanvasMode::World {
            depth_attachment: false,
            ..
        }
    );
    if depth_attachment {
        graph.import_texture("depth", modes::scene_depth(gpu, &mut textures, [width, height]));
    }
    graph.add_pass("scene", |pass| {
        pass.write_color("ldr", format);
        if depth_attachment {
            pass.read_depth("depth");
        }
    });
    acacia_render::engine::run_feature_passes(feature, &mut graph, world);
    graph.set_output("ldr");
    graph
        .execute_with_world(
            gpu,
            &mut pool,
            &mut buffer_pool,
            &mut textures,
            &mut buffers,
            &pipelines,
            &bind_groups,
            &samplers,
            world,
        )
        .expect("execute production UI passes");
    pollster::block_on(acacia_gpu::read_texture_rgba8(
        gpu,
        textures.texture(output).unwrap(),
        width,
        height,
    ))
}

pub fn pixel(pixels: &[u8], [x, y]: [u32; 2]) -> [u8; 4] {
    let start = ((y * SIZE + x) * 4) as usize;
    pixels[start..start + 4].try_into().unwrap()
}

pub fn assert_pixel(pixels: &[u8], point: [u32; 2], expected: [u8; 4], tolerance: u8) {
    let actual = pixel(pixels, point);
    assert!(
        actual
            .iter()
            .zip(expected)
            .all(|(value, expected)| value.abs_diff(expected) <= tolerance),
        "pixel {point:?}: expected {expected:?}, got {actual:?}",
    );
}
