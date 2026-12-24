//! A project compute shader writes a render texture through the write-only
//! storage texture binding reflected from its WGSL, on a real device.

use std::time::{Duration, Instant};

use acacia_gpu::engine::RenderTextureState;
use acacia_gpu::{
    BindGroupStore, BufferStore, ComputeBufferRegistry, ComputeDispatchContext, ComputeDispatchQueue,
    ComputeDispatchSize, ComputeShaderRegistry, ComputeStorageTextureLayout, PendingDispatch, PipelineCache,
    ReadbackRegistry, ReadbackStatus, RenderTextureRegistry, RuntimeTextureRegistry, SamplerCache, ShaderModuleStore,
    TextureFormat, TextureStore, execute_compute_dispatches,
};
use acacia_shader_aot::{ProjectShaderSource, build_player_shader_library};
use acacia_shader_test_support::shader_backend;

const SIDE: u32 = 4;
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
    let project = [ProjectShaderSource {
        library_key: "project://storage_write".to_string(),
        virtual_path: "assets/shaders/storage_write.wgsl".to_string(),
        source: SOURCE.to_string(),
    }];
    let (library, built) =
        build_player_shader_library(&[], &project, &[], &[shader_backend(&gpu)], None, &|| false).unwrap();
    let asset = built[0].asset.as_ref().unwrap();
    let package = acacia_shader::engine::shader_compute_package(asset, &library).unwrap();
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
    let mut readbacks = ReadbackRegistry::new();
    let request = readbacks.request_gpu_texture(&gpu, texture_store.texture(color).unwrap(), (SIDE, SIDE), 4, false);
    let deadline = Instant::now() + Duration::from_secs(30);
    while readbacks.poll(request, Some(&gpu)) == Some(ReadbackStatus::Pending) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(readbacks.status(request), Some(ReadbackStatus::Done));
    let texels: Vec<f32> = readbacks
        .get_data(request)
        .unwrap()
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&bytes| f32::from_le_bytes(bytes))
        .collect();
    let expected: Vec<f32> = (0..SIDE * SIDE).map(|index| index as f32 + 0.5).collect();
    assert_eq!(texels, expected);
}
