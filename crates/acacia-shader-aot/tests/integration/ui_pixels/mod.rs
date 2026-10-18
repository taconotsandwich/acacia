use std::sync::{Arc, OnceLock};

use acacia_ecs::World;
use acacia_gpu::{GpuDevice, TextureFormat};
use acacia_render::graph::RenderGraph;
use acacia_render::{RenderTargetSettings, ScreenSize};
use acacia_shader::{ShaderLibrary, ShaderVariantCache};
use acacia_shader_aot::{build_shader_library, ShaderBackend};
use acacia_ui_paint::batch::{BatchKind, UiBatch, UiCanvasDrawEntry};
use acacia_ui_paint::clip::ClipId;
use acacia_ui_paint::{UiDrawList, UiGpuBuffers, UiLayerEffect, UiLayerId, UiRectInstance};

pub const SIZE: u32 = 64;
mod atlas_growth;
mod backdrop;
mod canvas_lifecycle;
mod canvas_scale;
mod colors;
mod gallery;
mod glyph_alpha;
mod gradients;
mod image_mips;
mod modes;
mod resize;
mod shadows;
mod small_images;
mod streaming;
mod target_formats;
mod texture_sources;
mod world_entries;
mod world_text;
pub use modes::CanvasMode;

fn shaders(gpu: &GpuDevice) -> Arc<ShaderLibrary> {
    static WGPU: OnceLock<Arc<ShaderLibrary>> = OnceLock::new();
    static METAL: OnceLock<Arc<ShaderLibrary>> = OnceLock::new();
    static VULKAN: OnceLock<Arc<ShaderLibrary>> = OnceLock::new();
    let (cache, backend) = match gpu.backend().id {
        acacia_gpu::BackendId::WGPU => (&WGPU, ShaderBackend::Wgpu),
        acacia_gpu::BackendId::METAL => (&METAL, ShaderBackend::Metal),
        acacia_gpu::BackendId::VULKAN => (&VULKAN, ShaderBackend::Ash),
        backend => panic!("unsupported UI gallery backend: {backend:?}"),
    };
    Arc::clone(cache.get_or_init(|| {
        Arc::new(
            build_shader_library(
                &[(
                    "acacia-ui-paint",
                    acacia_ui_paint::shader_registry::VARIANT_SETS,
                )],
                &[backend],
            )
            .expect("compile production UI shader packages"),
        )
    }))
}

pub fn scene(effects: &[UiLayerEffect]) -> UiDrawList {
    let mut list = UiDrawList::new();
    list.rect_instances.push(UiRectInstance::solid(
        [16.0, 16.0],
        [24.0, 24.0],
        [1.0, 0.0, 0.0, 1.0],
    ));
    list.batches.push(UiBatch {
        kind: BatchKind::Rect,
        instance_start: 0,
        instance_count: 1,
        clip: ClipId::ROOT,
        image_source: None,
        image_sampler: Default::default(),
        transform: None,
        view_slot: 0,
    });
    let mut parent = UiLayerId::ROOT;
    let mut layers = Vec::new();
    for effect in effects {
        let layer = list.layers.open(parent, 0, 6.0);
        list.layers.set_effect(layer, effect.clone());
        layers.push(layer);
        parent = layer;
    }
    if parent != UiLayerId::ROOT {
        list.layers.grow(parent, [16.0, 16.0, 24.0, 24.0]);
    }
    for layer in layers.into_iter().rev() {
        list.layers.close(layer, 1);
    }
    list
}

pub fn render(gpu: &GpuDevice, list: UiDrawList, format: TextureFormat) -> Vec<u8> {
    render_in(gpu, list, format, CanvasMode::Overlay)
}

pub fn render_in(
    gpu: &GpuDevice,
    list: UiDrawList,
    format: TextureFormat,
    mode: CanvasMode,
) -> Vec<u8> {
    render_configured(gpu, list, format, mode, |_| {})
}

fn render_configured(
    gpu: &GpuDevice,
    list: UiDrawList,
    format: TextureFormat,
    mode: CanvasMode,
    configure: impl FnOnce(&mut World),
) -> Vec<u8> {
    let (world, feature) = configured_world(gpu, list, format, mode, configure);
    render_prepared(gpu, &world, feature.as_ref(), format, mode, [SIZE; 2])
}

fn configured_world(
    gpu: &GpuDevice,
    list: UiDrawList,
    format: TextureFormat,
    mode: CanvasMode,
    configure: impl FnOnce(&mut World),
) -> (World, Box<dyn acacia_render::feature::RenderFeature>) {
    let mut world = World::new();
    world.insert_resource(gpu.clone());
    world.insert_resource(ShaderVariantCache::new(shaders(gpu)));
    world.insert_resource(RenderTargetSettings {
        ldr_format: format,
        ..Default::default()
    });
    world.insert_resource(ScreenSize {
        width: SIZE,
        height: SIZE,
    });
    world.insert_resource(acacia_ui_text::GlyphAtlas::new());
    world.insert_resource(UiGpuBuffers::new());
    let feature = modes::prepare(
        &mut world,
        UiCanvasDrawEntry {
            entity: acacia_core::Entity::new(0, 1),
            target_window: acacia_window::PRIMARY_WINDOW_ID,
            sort_order: 0,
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
    acacia_ui_paint::ui_gpu_upload_system(&mut world);
    assert!(world
        .get_resource::<acacia_ui_paint::UiPipelines>()
        .is_some());
    if !world.resource::<UiDrawList>().batches.is_empty() {
        assert!(world
            .resource::<UiGpuBuffers>()
            .frame()
            .view_buffer
            .is_some());
    }
    (world, feature)
}

fn render_prepared(
    gpu: &GpuDevice,
    world: &World,
    feature: &dyn acacia_render::feature::RenderFeature,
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
        &acacia_gpu::TextureDescriptor {
            label: "ui_pixel_output",
            size: acacia_gpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            format,
            usage: acacia_gpu::TextureUsages::RENDER_ATTACHMENT
                | acacia_gpu::TextureUsages::COPY_SRC
                | acacia_gpu::TextureUsages::TEXTURE_BINDING,
            mip_level_count: 1,
            sample_count: 1,
            dimension: acacia_gpu::TextureDimension::D2,
        },
    );
    // The overlay draws into the frame target, the other features into LDR.
    let Some(acacia_render::PipelineSlot::Color(target)) = feature.produces().into_iter().next()
    else {
        panic!("a UI feature draws into a color target");
    };
    let mut graph = RenderGraph::new(width, height);
    graph.import_texture(&target, output);
    let depth_attachment = !matches!(
        mode,
        CanvasMode::World {
            depth_attachment: false,
            ..
        }
    );
    if depth_attachment {
        graph.import_texture(
            "depth",
            modes::scene_depth(gpu, &mut textures, [width, height]),
        );
    }
    graph.add_pass("scene", |pass| {
        pass.write_color(&target, format);
        if depth_attachment {
            pass.read_depth("depth");
        }
    });
    feature.build(&mut graph, world);
    graph.set_output(&target);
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
