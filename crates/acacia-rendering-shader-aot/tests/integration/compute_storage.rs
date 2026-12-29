//! A project compute shader writes a render texture through the write-only
//! storage texture binding reflected from its WGSL, on a real device.

#[path = "../../../acacia-shader-test-support/src/fixtures/compute_kernel.rs"]
mod compute_kernel;

use acacia_gpu::engine::RenderTextureState;
use acacia_gpu::{
    BindGroupStore, BufferStore, ComputeBufferRegistry, ComputeDispatchContext, ComputeDispatchQueue,
    ComputeDispatchSize, ComputeShaderRegistry, ComputeStorageTextureLayout, PendingDispatch, PipelineCache,
    RenderTextureRegistry, RuntimeTextureRegistry, SamplerCache, ShaderModuleStore, TextureFormat, TextureStore,
    execute_compute_dispatches,
};
use compute_kernel::{SIDE, compute_package, texels};

const SOURCE: &str = "
@group(0) @binding(0) var image: texture_storage_2d<r32float, write>;

@compute @workgroup_size(4, 4, 1)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    textureStore(image, vec2<i32>(id.xy), vec4<f32>(f32(id.x + 4u * id.y) + 0.5, 0.0, 0.0, 1.0));
}
";

#[test]
fn project_compute_shader_writes_a_render_texture_through_its_storage_binding() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let package = compute_package(&gpu, SOURCE);
    assert_eq!(
        package.metadata().storage_textures(),
        [ComputeStorageTextureLayout {
            name: "image".to_string(),
            binding: 0,
            format: TextureFormat::R32Float,
        }]
    );

    let mut modules = ShaderModuleStore::new();
    let mut shaders = ComputeShaderRegistry::new();
    let shader = shaders.load_package(package, &gpu, &mut modules).unwrap();
    let mut render_textures = RenderTextureRegistry::new();
    let image = render_textures.create(SIDE, SIDE, TextureFormat::R32Float).unwrap();
    assert_eq!(
        shaders.set_storage_texture_binding(shader, "image", image, TextureFormat::R32Float, 1),
        Ok(())
    );

    let mut queue = ComputeDispatchQueue::new();
    queue.push(PendingDispatch {
        shader_handle: shader,
        kernel_index: shaders.find_kernel(shader, "main").unwrap(),
        size: ComputeDispatchSize::groups([1, 1, 1]).unwrap(),
    });
    let mut bind_groups = BindGroupStore::new();
    let mut buffer_store = BufferStore::new();
    let mut texture_store = TextureStore::new();
    let mut runtime_textures = RuntimeTextureRegistry::new();
    let mut pipeline_cache = PipelineCache::new();
    let sampler_cache = SamplerCache::new();
    let mut context = ComputeDispatchContext {
        gpu: &gpu,
        shader_modules: &modules,
        bind_groups: &mut bind_groups,
        buffer_store: &mut buffer_store,
        texture_store: &mut texture_store,
        runtime_textures: &mut runtime_textures,
        render_textures: &mut render_textures,
        sampler_cache: &sampler_cache,
        pipeline_cache: &mut pipeline_cache,
    };
    let dispatched = execute_compute_dispatches(
        &mut queue,
        &mut shaders,
        &mut ComputeBufferRegistry::new(),
        &mut context,
    );
    assert_eq!(dispatched.unwrap(), 1);

    let color = RenderTextureState::of(render_textures.get(image).unwrap())
        .color_texture
        .unwrap();
    let expected: Vec<f32> = (0..SIDE * SIDE).map(|index| index as f32 + 0.5).collect();
    assert_eq!(texels(&gpu, &texture_store, color), expected);
}

#[test]
fn compute_shader_reads_runtime_and_render_textures_and_writes_storage_texture() {
    use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};

    const READ_WRITE: &str = "
@group(0) @binding(0) var runtime_tex: texture_2d<f32>;
@group(0) @binding(1) var render_tex: texture_2d<f32>;
@group(0) @binding(2) var output_tex: texture_storage_2d<rgba8unorm, write>;

@compute @workgroup_size(4, 4, 1)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let coord = vec2<i32>(id.xy);
    let a = textureLoad(runtime_tex, coord, 0);
    let b = textureLoad(render_tex, coord, 0);
    textureStore(output_tex, coord, vec4<f32>(a.r, b.g, a.b, 1.0));
}
";

    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let package = compute_package(&gpu, READ_WRITE);
    let mut modules = ShaderModuleStore::new();
    let mut shaders = ComputeShaderRegistry::new();
    let shader = shaders.load_package(package, &gpu, &mut modules).unwrap();

    let mut texture_store = TextureStore::new();
    let mut runtime_textures = RuntimeTextureRegistry::new();
    let mut render_textures = RenderTextureRegistry::new();

    let runtime_tex = runtime_textures
        .create(SIDE, SIDE, TextureFormat::Rgba8Unorm, gpu.limits())
        .unwrap();
    let runtime_pixels = [200u8, 10, 50, 255].repeat((SIDE * SIDE) as usize);
    assert!(runtime_textures.set_pixels(runtime_tex, &runtime_pixels));

    let render_tex = render_textures
        .create_with_gpu(SIDE, SIDE, TextureFormat::Rgba8Unorm, &gpu, &mut texture_store)
        .unwrap();
    let render_gpu = RenderTextureState::of(render_textures.get(render_tex).unwrap())
        .color_texture
        .unwrap();
    let render_pixels = [0u8, 150, 0, 255].repeat((SIDE * SIDE) as usize);
    texture_store
        .write(
            &gpu,
            render_gpu,
            &render_pixels,
            acacia_rhi::BufferDataLayout {
                offset: 0,
                bytes_per_row: Some(SIDE * 4),
                rows_per_image: Some(SIDE),
            },
            acacia_rhi::Extent3d {
                width: SIDE,
                height: SIDE,
                depth_or_array_layers: 1,
            },
        )
        .unwrap();

    let output_tex = render_textures.create(SIDE, SIDE, TextureFormat::Rgba8Unorm).unwrap();

    assert_eq!(
        shaders.set_texture_binding(
            shader,
            "runtime_tex",
            texture_ref_from_parts(TextureRefParts::Runtime(runtime_tex.value()))
        ),
        Ok(())
    );
    assert_eq!(
        shaders.set_texture_binding(
            shader,
            "render_tex",
            texture_ref_from_parts(TextureRefParts::Render(render_tex.value()))
        ),
        Ok(())
    );
    assert_eq!(
        shaders.set_storage_texture_binding(shader, "output_tex", output_tex, TextureFormat::Rgba8Unorm, 1),
        Ok(())
    );

    let mut queue = ComputeDispatchQueue::new();
    queue.push(PendingDispatch {
        shader_handle: shader,
        kernel_index: shaders.find_kernel(shader, "main").unwrap(),
        size: ComputeDispatchSize::groups([1, 1, 1]).unwrap(),
    });
    let mut bind_groups = BindGroupStore::new();
    let mut buffer_store = BufferStore::new();
    let mut pipeline_cache = PipelineCache::new();
    let sampler_cache = SamplerCache::new();
    let mut context = ComputeDispatchContext {
        gpu: &gpu,
        shader_modules: &modules,
        bind_groups: &mut bind_groups,
        buffer_store: &mut buffer_store,
        texture_store: &mut texture_store,
        runtime_textures: &mut runtime_textures,
        render_textures: &mut render_textures,
        sampler_cache: &sampler_cache,
        pipeline_cache: &mut pipeline_cache,
    };
    let dispatched = execute_compute_dispatches(
        &mut queue,
        &mut shaders,
        &mut ComputeBufferRegistry::new(),
        &mut context,
    );
    assert_eq!(dispatched.unwrap(), 1);

    let color = RenderTextureState::of(render_textures.get(output_tex).unwrap())
        .color_texture
        .unwrap();
    let pixels = pollster::block_on(acacia_gpu::read_texture_rgba8(
        &gpu,
        texture_store.texture(color).unwrap(),
        SIDE,
        SIDE,
    ));
    assert_eq!(pixels, [200u8, 150, 50, 255].repeat((SIDE * SIDE) as usize));
}
