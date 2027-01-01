//! A project compute shader writes a render texture through the write-only
//! storage texture binding reflected from its WGSL, on a real device.

#[path = "../../../acacia-shader-test-support/src/fixtures/compute_kernel.rs"]
mod compute_kernel;

use acacia_gpu::compute_shader::ComputeInputError;
use acacia_gpu::engine::RuntimeRenderTextureState;
use acacia_gpu::{
    BindGroupStore, BufferStore, ComputeBufferHandle, ComputeBufferRegistry, ComputeDispatchContext,
    ComputeDispatchQueue, ComputeDispatchSize, ComputeShaderHandle, ComputeShaderRegistry, ComputeStorageTextureLayout,
    PendingDispatch, PipelineCache, RuntimeRenderTextureRegistry, RuntimeTextureRegistry, SamplerCache,
    ShaderModuleStore, TextureFormat, TextureStore, execute_compute_dispatches,
};
use compute_kernel::{SIDE, compute_package, texels};

const SOURCE: &str = "
var image: texture_storage_2d<r32float, write>;

@compute @workgroup_size(4, 4, 1)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    textureStore(image, vec2<i32>(id.xy), vec4<f32>(f32(id.x + 4u * id.y) + 0.5, 0.0, 0.0, 1.0));
}
";

/// Sets the storage texture input `name` of `shader` to `texture`, an
/// `R32Float` render texture.
fn set_storage(
    shaders: &mut ComputeShaderRegistry,
    shader: ComputeShaderHandle,
    name: &str,
    texture: acacia_rhi::Handle<acacia_gpu::runtime_render_texture::RuntimeRenderTextureEntry>,
) -> Result<(), ComputeInputError> {
    let input = shaders.input(shader, name)?;
    shaders.set_storage_texture_binding(shader, input, Some((texture, TextureFormat::R32Float, 1)))
}

/// Sets the storage buffer input `values` of `shader` to `buffer`.
fn set_values(shaders: &mut ComputeShaderRegistry, shader: ComputeShaderHandle, buffer: ComputeBufferHandle) {
    let input = shaders.input(shader, "values").unwrap();
    assert_eq!(shaders.set_buffer_binding(shader, input, Some(buffer)), Ok(()));
}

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
    let mut runtime_render_textures = RuntimeRenderTextureRegistry::new();
    let image = runtime_render_textures
        .create(SIDE, SIDE, TextureFormat::R32Float)
        .unwrap();
    assert_eq!(set_storage(&mut shaders, shader, "image", image), Ok(()));

    let mut queue = ComputeDispatchQueue::new();
    queue.push(PendingDispatch {
        shader_handle: shader,
        kernel: shaders.kernel(shader, "main").unwrap(),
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
        runtime_render_textures: &mut runtime_render_textures,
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

    let color = RuntimeRenderTextureState::of(runtime_render_textures.get(image).unwrap())
        .color_texture
        .unwrap();
    let expected: Vec<f32> = (0..SIDE * SIDE).map(|index| index as f32 + 0.5).collect();
    assert_eq!(texels(&gpu, &texture_store, color), expected);
}

#[test]
fn compute_shader_reads_runtime_and_render_textures_and_writes_storage_texture() {
    use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};

    const READ_WRITE: &str = "
var runtime_tex: texture_2d<f32>;
var render_tex: texture_2d<f32>;
var output_tex: texture_storage_2d<r32float, write>;

@compute @workgroup_size(4, 4, 1)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let coord = vec2<i32>(id.xy);
    let a = textureLoad(runtime_tex, coord, 0);
    let b = textureLoad(render_tex, coord, 0);
    let packed = round(a.r * 255.0) + round(b.r) * 256.0 + round(a.b * 255.0) * 65536.0;
    textureStore(output_tex, coord, vec4<f32>(packed, 0.0, 0.0, 1.0));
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
    let mut runtime_render_textures = RuntimeRenderTextureRegistry::new();

    let runtime_tex = runtime_textures
        .create(SIDE, SIDE, TextureFormat::Rgba8Unorm, gpu.limits())
        .unwrap();
    let runtime_pixels = [200u8, 10, 50, 255].repeat((SIDE * SIDE) as usize);
    runtime_textures.set_pixels(runtime_tex, &runtime_pixels).unwrap();

    let render_tex = runtime_render_textures
        .create_with_gpu(SIDE, SIDE, TextureFormat::R32Float, &gpu, &mut texture_store)
        .unwrap();
    let render_gpu = RuntimeRenderTextureState::of(runtime_render_textures.get(render_tex).unwrap())
        .color_texture
        .unwrap();
    let render_pixels = 150.0f32.to_le_bytes().repeat((SIDE * SIDE) as usize);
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

    let output_tex = runtime_render_textures
        .create(SIDE, SIDE, TextureFormat::R32Float)
        .unwrap();

    let runtime_tex_input = shaders.input(shader, "runtime_tex").unwrap();
    let render_tex_input = shaders.input(shader, "render_tex").unwrap();
    assert_eq!(
        shaders.set_texture_binding(
            shader,
            runtime_tex_input,
            texture_ref_from_parts(TextureRefParts::RuntimeTexture(runtime_tex.value()))
        ),
        Ok(())
    );
    assert_eq!(
        shaders.set_texture_binding(
            shader,
            render_tex_input,
            texture_ref_from_parts(TextureRefParts::RuntimeRenderTexture(render_tex.value()))
        ),
        Ok(())
    );
    assert_eq!(set_storage(&mut shaders, shader, "output_tex", output_tex), Ok(()));

    let mut queue = ComputeDispatchQueue::new();
    queue.push(PendingDispatch {
        shader_handle: shader,
        kernel: shaders.kernel(shader, "main").unwrap(),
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
        runtime_render_textures: &mut runtime_render_textures,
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

    let color = RuntimeRenderTextureState::of(runtime_render_textures.get(output_tex).unwrap())
        .color_texture
        .unwrap();
    let expected = vec![200.0 + 150.0 * 256.0 + 50.0 * 65536.0; (SIDE * SIDE) as usize];
    assert_eq!(texels(&gpu, &texture_store, color), expected);
}

#[test]
fn buffer_readback_requested_in_dispatch_frame_reads_post_dispatch_bytes() {
    use acacia_app::App;
    use acacia_gpu::{BufferReadbackQueue, GpuComputePlugin, GpuPlugin, ReadbackRegistry, ReadbackStatus};

    const ADD_100: &str = "
var<storage, read_write> values: array<u32>;

@compute @workgroup_size(4, 1, 1)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    values[id.x] = values[id.x] + 100u;
}
";

    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let package = compute_package(&gpu, ADD_100);
    let mut app = App::new();
    GpuPlugin::insert_device(&mut app, gpu.clone());
    app.add_plugin(GpuComputePlugin);

    let shader = app
        .world
        .resource_scope::<ComputeShaderRegistry, _>(|world, mut shaders| {
            let mut modules = world.resource_mut::<ShaderModuleStore>();
            shaders.load_package(package, &gpu, &mut modules).unwrap()
        })
        .unwrap();
    let buffer = {
        let mut buffers = app.world.resource_mut::<ComputeBufferRegistry>();
        let handle = buffers.create(4, 4).unwrap();
        let initial: Vec<u8> = [1u32, 2, 3, 4].iter().flat_map(|v| v.to_le_bytes()).collect();
        assert_eq!(buffers.set_data(handle, &initial), Ok(()));
        handle
    };
    set_values(&mut app.world.resource_mut::<ComputeShaderRegistry>(), shader, buffer);

    // Queue dispatch, both Rust and C# registry readbacks, and drop the buffer
    // in the same frame before app.update().
    let kernel = app
        .world
        .resource::<ComputeShaderRegistry>()
        .kernel(shader, "main")
        .unwrap();
    app.world.resource_mut::<ComputeDispatchQueue>().push(PendingDispatch {
        shader_handle: shader,
        kernel,
        size: ComputeDispatchSize::groups([1, 1, 1]).unwrap(),
    });
    let rust_request = app.world.resource_mut::<BufferReadbackQueue>().enqueue(buffer);
    let csharp_slot = app.world.resource_mut::<ReadbackRegistry>().request_pending();
    app.world
        .resource_mut::<BufferReadbackQueue>()
        .enqueue_registry(buffer, csharp_slot);
    app.world
        .resource::<ComputeBufferRegistry>()
        .dropped_handles()
        .push(buffer);

    app.update();

    assert!(
        app.world.resource::<ComputeBufferRegistry>().get(buffer).is_none(),
        "ComputeRelease must still destroy the dropped buffer after BufferReadback"
    );

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while !rust_request.done() && rust_request.error().is_none() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert!(rust_request.done());
    let mut bytes = Vec::new();
    assert_eq!(rust_request.get_data_into(&mut bytes), Ok(16));
    let got_rust: Vec<u32> = bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&chunk| u32::from_le_bytes(chunk))
        .collect();
    assert_eq!(
        got_rust,
        vec![101, 102, 103, 104],
        "Rust buffer readback requested in the dispatch frame must read the dispatch output"
    );

    while app
        .world
        .resource_mut::<ReadbackRegistry>()
        .poll(csharp_slot, Some(&gpu))
        == Some(ReadbackStatus::Pending)
        && std::time::Instant::now() < deadline
    {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert_eq!(
        app.world.resource::<ReadbackRegistry>().status(csharp_slot),
        Some(ReadbackStatus::Done)
    );
    let got_csharp: Vec<u32> = app
        .world
        .resource::<ReadbackRegistry>()
        .get_data(csharp_slot)
        .unwrap()
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&chunk| u32::from_le_bytes(chunk))
        .collect();
    assert_eq!(
        got_csharp,
        vec![101, 102, 103, 104],
        "C# buffer readback requested in the dispatch frame must read the dispatch output"
    );
}

#[test]
fn render_texture_readbacks_requested_in_dispatch_frame_read_current_frame_in_both_languages() {
    use acacia_app::App;
    use acacia_gpu::{GpuComputePlugin, GpuPlugin, ReadbackRegistry, ReadbackStatus, TextureReadbackQueue};

    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let package = compute_package(&gpu, SOURCE);
    let mut app = App::new();
    GpuPlugin::insert_device(&mut app, gpu.clone());
    app.add_plugin(GpuComputePlugin);

    let shader = app
        .world
        .resource_scope::<ComputeShaderRegistry, _>(|world, mut shaders| {
            let mut modules = world.resource_mut::<ShaderModuleStore>();
            shaders.load_package(package, &gpu, &mut modules).unwrap()
        })
        .unwrap();
    let image = app
        .world
        .resource_scope::<RuntimeRenderTextureRegistry, _>(|world, mut runtime_render_textures| {
            let mut textures = world.resource_mut::<TextureStore>();
            let handle = runtime_render_textures
                .create_with_gpu(SIDE, SIDE, TextureFormat::R32Float, &gpu, &mut textures)
                .unwrap();
            let color = RuntimeRenderTextureState::of(runtime_render_textures.get(handle).unwrap())
                .color_texture
                .unwrap();
            let zeros = vec![0u8; (SIDE * SIDE * 4) as usize];
            textures
                .write(
                    &gpu,
                    color,
                    &zeros,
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
            handle
        })
        .unwrap();
    assert_eq!(
        set_storage(
            &mut app.world.resource_mut::<ComputeShaderRegistry>(),
            shader,
            "image",
            image
        ),
        Ok(())
    );

    let kernel = app
        .world
        .resource::<ComputeShaderRegistry>()
        .kernel(shader, "main")
        .unwrap();
    app.world.resource_mut::<ComputeDispatchQueue>().push(PendingDispatch {
        shader_handle: shader,
        kernel,
        size: ComputeDispatchSize::groups([1, 1, 1]).unwrap(),
    });
    let rust_request = app.world.resource_mut::<TextureReadbackQueue>().enqueue(image);
    let csharp_slot = app.world.resource_mut::<ReadbackRegistry>().request_pending();
    app.world
        .resource_mut::<TextureReadbackQueue>()
        .enqueue_registry(image, csharp_slot);

    app.update();

    let expected: Vec<f32> = (0..SIDE * SIDE).map(|index| index as f32 + 0.5).collect();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while !rust_request.done() && rust_request.error().is_none() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert!(rust_request.done());
    let mut rust_bytes = Vec::new();
    assert_eq!(rust_request.get_data_into(&mut rust_bytes), Ok(64));
    let got_rust: Vec<f32> = rust_bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&chunk| f32::from_le_bytes(chunk))
        .collect();
    assert_eq!(got_rust, expected);

    while app
        .world
        .resource_mut::<ReadbackRegistry>()
        .poll(csharp_slot, Some(&gpu))
        == Some(ReadbackStatus::Pending)
        && std::time::Instant::now() < deadline
    {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert_eq!(
        app.world.resource::<ReadbackRegistry>().status(csharp_slot),
        Some(ReadbackStatus::Done)
    );
    let got_csharp: Vec<f32> = app
        .world
        .resource::<ReadbackRegistry>()
        .get_data(csharp_slot)
        .unwrap()
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&chunk| f32::from_le_bytes(chunk))
        .collect();
    assert_eq!(got_csharp, expected);
}

#[test]
fn frame_one_buffer_readback_is_isolated_from_frame_two_overwrite() {
    use acacia_app::App;
    use acacia_gpu::{BufferReadbackQueue, GpuComputePlugin, GpuPlugin};

    const ADD_100: &str = "
var<storage, read_write> values: array<u32>;

@compute @workgroup_size(4, 1, 1)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    values[id.x] = values[id.x] + 100u;
}
";

    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let package = compute_package(&gpu, ADD_100);
    let mut app = App::new();
    GpuPlugin::insert_device(&mut app, gpu.clone());
    app.add_plugin(GpuComputePlugin);

    let shader = app
        .world
        .resource_scope::<ComputeShaderRegistry, _>(|world, mut shaders| {
            let mut modules = world.resource_mut::<ShaderModuleStore>();
            shaders.load_package(package, &gpu, &mut modules).unwrap()
        })
        .unwrap();
    let buffer = app.world.resource_mut::<ComputeBufferRegistry>().create(4, 4).unwrap();
    set_values(&mut app.world.resource_mut::<ComputeShaderRegistry>(), shader, buffer);
    let kernel = app
        .world
        .resource::<ComputeShaderRegistry>()
        .kernel(shader, "main")
        .unwrap();

    // Frame 1: upload [1, 2, 3, 4], dispatch (+100 -> [101..104]), request readback.
    let frame1_in: Vec<u8> = [1u32, 2, 3, 4].iter().flat_map(|v| v.to_le_bytes()).collect();
    assert_eq!(
        app.world
            .resource_mut::<ComputeBufferRegistry>()
            .set_data(buffer, &frame1_in),
        Ok(())
    );
    app.world.resource_mut::<ComputeDispatchQueue>().push(PendingDispatch {
        shader_handle: shader,
        kernel,
        size: ComputeDispatchSize::groups([1, 1, 1]).unwrap(),
    });
    let req1 = app.world.resource_mut::<BufferReadbackQueue>().enqueue(buffer);
    app.update();

    // Frame 2: immediately overwrite with [500, 600, 700, 800], dispatch (+100 -> [600..900]).
    let frame2_in: Vec<u8> = [500u32, 600, 700, 800].iter().flat_map(|v| v.to_le_bytes()).collect();
    assert_eq!(
        app.world
            .resource_mut::<ComputeBufferRegistry>()
            .set_data(buffer, &frame2_in),
        Ok(())
    );
    app.world.resource_mut::<ComputeDispatchQueue>().push(PendingDispatch {
        shader_handle: shader,
        kernel,
        size: ComputeDispatchSize::groups([1, 1, 1]).unwrap(),
    });
    let req2 = app.world.resource_mut::<BufferReadbackQueue>().enqueue(buffer);
    app.update();

    let read_u32s = |req: &acacia_gpu::GpuReadbackRequest| -> Vec<u32> {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while !req.done() && req.error().is_none() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert!(req.done());
        let mut bytes = Vec::new();
        assert_eq!(req.get_data_into(&mut bytes), Ok(16));
        bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&chunk| u32::from_le_bytes(chunk))
            .collect()
    };

    assert_eq!(read_u32s(&req1), vec![101, 102, 103, 104]);
    assert_eq!(read_u32s(&req2), vec![600, 700, 800, 900]);
}
