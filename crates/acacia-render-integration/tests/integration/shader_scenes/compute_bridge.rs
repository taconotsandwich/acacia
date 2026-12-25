//! The runtime's compute bridge gives a render graph pass's texture writes
//! to the kernel's storage texture bindings by name.

use acacia_ecs::World;
use acacia_gpu::{
    BindGroupStore, BufferPool, BufferStore, ComputeShaderHandle, ComputeShaderRegistry, GpuDevice, GpuTextureId,
    PipelineCache, RenderTextureRegistry, SamplerCache, ShaderModuleStore, TextureFormat, TexturePool, TextureStore,
};
use acacia_render::ComputeDispatchDesc;
use acacia_render::engine::{RhiRenderGraph, unwrap_rhi_graph, wrap_rhi_graph};
use acacia_rhi::{Extent3d, TextureDescriptor, TextureDimension, TextureUsages};
use acacia_runtime::compute_bridge::install_render_graph_compute_bridge;

use crate::compute_kernel::{SIDE, compute_package, texels};

/// The bindings share a format, so a write given to the wrong one still
/// dispatches and shows in the texels.
const SOURCE: &str = "
@group(0) @binding(0) var image: texture_storage_2d<r32float, write>;
@group(0) @binding(1) var mask: texture_storage_2d<r32float, write>;

@compute @workgroup_size(4, 4, 1)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let index = f32(id.x + 4u * id.y);
    textureStore(image, vec2<i32>(id.xy), vec4<f32>(index + 0.5, 0.0, 0.0, 1.0));
    textureStore(mask, vec2<i32>(id.xy), vec4<f32>(index + 100.0, 0.0, 0.0, 1.0));
}
";

fn written(offset: f32) -> Vec<f32> {
    (0..SIDE * SIDE).map(|index| index as f32 + offset).collect()
}

/// The shader's registry and handle, with its module in `modules`.
fn load(gpu: &GpuDevice, modules: &mut ShaderModuleStore) -> (ComputeShaderRegistry, ComputeShaderHandle) {
    let mut shaders = ComputeShaderRegistry::new();
    let shader = shaders
        .load_package(compute_package(gpu, SOURCE), gpu, modules)
        .unwrap();
    (shaders, shader)
}

fn bridge_world(modules: ShaderModuleStore, shaders: ComputeShaderRegistry, images: RenderTextureRegistry) -> World {
    let mut world = World::new();
    world.insert_resource(modules);
    world.insert_resource(shaders);
    world.insert_resource(images);
    install_render_graph_compute_bridge(&mut world);
    world
}

fn storage_texture(gpu: &GpuDevice, textures: &mut TextureStore) -> GpuTextureId {
    textures.create(
        gpu,
        &TextureDescriptor::new(
            Extent3d {
                width: SIDE,
                height: SIDE,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            acacia_rhi::TextureFormat::R32Float,
            TextureUsages::STORAGE_BINDING | TextureUsages::COPY_SRC,
        ),
    )
}

/// Runs the kernel in one graph pass that writes `writes` in their order,
/// each a texture and its name in the graph. The first is the graph's output.
fn run_graph(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    world: &World,
    shader: ComputeShaderHandle,
    writes: &[(&str, GpuTextureId)],
) {
    let mut rhi = RhiRenderGraph::new(SIDE, SIDE);
    for &(name, texture) in writes {
        rhi.import_texture(name, texture);
    }
    rhi.set_output(writes[0].0);
    let mut graph = wrap_rhi_graph(rhi, Some(world));
    let handles: Vec<_> = writes.iter().map(|(name, _)| graph.texture(name).unwrap()).collect();
    graph
        .add_compute_pass("storage", |pass| {
            for &handle in &handles {
                pass.write_texture(handle)?;
            }
            pass.dispatch(ComputeDispatchDesc::new(shader.value(), "main", 1, 1, 1))
        })
        .unwrap();
    unwrap_rhi_graph(graph)
        .execute_with_world(
            gpu,
            &mut TexturePool::new(),
            &mut BufferPool::new(),
            textures,
            &mut BufferStore::new(),
            &PipelineCache::new(),
            &BindGroupStore::new(),
            &SamplerCache::new(),
            world,
        )
        .unwrap();
}

#[test]
fn graph_writes_reach_the_storage_textures_of_their_names() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut modules = ShaderModuleStore::new();
    let (shaders, shader) = load(&gpu, &mut modules);
    let world = bridge_world(modules, shaders, RenderTextureRegistry::new());
    let mut textures = TextureStore::new();
    let mask = storage_texture(&gpu, &mut textures);
    let image = storage_texture(&gpu, &mut textures);

    run_graph(&gpu, &mut textures, &world, shader, &[("mask", mask), ("image", image)]);

    assert_eq!(texels(&gpu, &textures, mask), written(100.0));
    assert_eq!(texels(&gpu, &textures, image), written(0.5));
}

#[test]
fn a_storage_texture_no_write_names_takes_the_script_render_texture() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut modules = ShaderModuleStore::new();
    let (mut shaders, shader) = load(&gpu, &mut modules);
    let mut textures = TextureStore::new();
    let mut images = RenderTextureRegistry::new();
    let image = images.create(SIDE, SIDE, TextureFormat::R32Float).unwrap();
    let color = images
        .ensure_gpu_target(image, &gpu, &mut textures)
        .unwrap()
        .color_texture;
    assert!(shaders.set_storage_texture_binding(shader, "image", image.value()));
    let world = bridge_world(modules, shaders, images);
    let mask = storage_texture(&gpu, &mut textures);

    run_graph(&gpu, &mut textures, &world, shader, &[("mask", mask)]);

    assert_eq!(texels(&gpu, &textures, color), written(0.5));
    assert_eq!(texels(&gpu, &textures, mask), written(100.0));
}
