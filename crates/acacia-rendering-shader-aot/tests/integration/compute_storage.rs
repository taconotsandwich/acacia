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
    assert!(shaders.set_storage_texture_binding(shader, "image", image.value()));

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
