//! The runtime's compute bridge gives a render graph pass's texture writes
//! to the kernel's storage texture bindings by name.

use acacia_core::Vector4;
use acacia_ecs::World;
use acacia_gpu::engine::ComputeShaderRef;
use acacia_gpu::{
    BindGroupStore, BufferPool, BufferStore, ComputeShaderHandle, ComputeShaderRegistry, GpuDevice, GpuTextureId,
    PipelineCache, RuntimeRenderTextureRegistry, SamplerCache, ShaderModuleStore, TextureFormat, TexturePool,
    TextureStore,
};
use acacia_render::engine::{RhiRenderGraph, unwrap_rhi_graph, wrap_rhi_graph};
use acacia_render::{ComputeDispatchDesc, ComputePassBuilder, RenderGraphError};
use acacia_rhi::{Extent3d, TextureDescriptor, TextureDimension, TextureUsages};
use acacia_runtime::compute_bridge::install_render_graph_compute_bridge;

use crate::compute_kernel::{SIDE, compute_package, texels};

/// The bindings share a format, so a write given to the wrong one still
/// dispatches and shows in the texels.
const SOURCE: &str = "
var image: texture_storage_2d<r32float, write>;
var mask: texture_storage_2d<r32float, write>;

@compute @workgroup_size(4, 4, 1)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let index = f32(id.x + 4u * id.y);
    textureStore(image, vec2<i32>(id.xy), vec4<f32>(index + 0.5, 0.0, 0.0, 1.0));
    textureStore(mask, vec2<i32>(id.xy), vec4<f32>(index + 100.0, 0.0, 0.0, 1.0));
}
";

/// A shader of the registry, as the script type that owns one names it.
struct Shader(ComputeShaderHandle);

impl ComputeShaderRef for Shader {
    fn compute_shader_bits(&self) -> u64 {
        self.0.value()
    }
}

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

fn bridge_world(
    modules: ShaderModuleStore,
    shaders: ComputeShaderRegistry,
    images: RuntimeRenderTextureRegistry,
) -> World {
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
    let kernel = world
        .resource::<ComputeShaderRegistry>()
        .kernel(shader, "main")
        .unwrap();
    let desc = ComputeDispatchDesc::new(&Shader(shader), kernel, 1, 1, 1);
    run_pass(gpu, textures, world, writes, |pass| pass.dispatch(desc));
}

/// Runs one graph pass that writes `writes` in their order and does what
/// `record` gives it. The first write is the graph's output.
fn run_pass(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    world: &World,
    writes: &[(&str, GpuTextureId)],
    record: impl FnOnce(&mut ComputePassBuilder<'_>) -> Result<(), RenderGraphError>,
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
            record(pass)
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
    let world = bridge_world(modules, shaders, RuntimeRenderTextureRegistry::new());
    let mut textures = TextureStore::new();
    let mask = storage_texture(&gpu, &mut textures);
    let image = storage_texture(&gpu, &mut textures);

    run_graph(&gpu, &mut textures, &world, shader, &[("mask", mask), ("image", image)]);

    assert_eq!(texels(&gpu, &textures, mask), written(100.0));
    assert_eq!(texels(&gpu, &textures, image), written(0.5));
}

#[test]
fn each_dispatch_of_a_pass_takes_the_inputs_of_its_own_shader() {
    const OFFSET_TEXELS: &str = "
struct Params {
    gain: vec4<f32>,
    offset: f32,
}
var<uniform> params: Params;
var image: texture_storage_2d<r32float, write>;

@compute @workgroup_size(4, 4, 1)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let index = f32(id.x + 4u * id.y);
    textureStore(image, vec2<i32>(id.xy), vec4<f32>(index * params.gain.x + params.offset, 0.0, 0.0, 1.0));
}
";
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut modules = ShaderModuleStore::new();
    let mut shaders = ComputeShaderRegistry::new();
    let mut load = || {
        shaders
            .load_package(compute_package(&gpu, OFFSET_TEXELS), &gpu, &mut modules)
            .unwrap()
    };
    let (shown, other) = (load(), load());
    let input = |shader, name| shaders.input(shader, name).unwrap();
    let (gain, offset) = (input(shown, "gain"), input(shown, "offset"));
    let (other_gain, other_offset) = (input(other, "gain"), input(other, "offset"));
    let kernel = |shader| shaders.kernel(shader, "main").unwrap();
    let other_dispatch = ComputeDispatchDesc::new(&Shader(other), kernel(other), 1, 1, 1);
    let shown_dispatch = ComputeDispatchDesc::new(&Shader(shown), kernel(shown), 1, 1, 1);
    let world = bridge_world(modules, shaders, RuntimeRenderTextureRegistry::new());
    let mut textures = TextureStore::new();
    let image = storage_texture(&gpu, &mut textures);

    run_pass(&gpu, &mut textures, &world, &[("image", image)], |pass| {
        pass.set_global_vector(gain, Vector4::new(2.0, 0.0, 0.0, 0.0))?;
        pass.set_global_float(offset, 7.0)?;
        pass.set_global_vector(other_gain, Vector4::new(5.0, 0.0, 0.0, 0.0))?;
        pass.set_global_float(other_offset, 90.0)?;
        pass.dispatch(other_dispatch)?;
        pass.dispatch(shown_dispatch)
    });

    let expected: Vec<f32> = (0..SIDE * SIDE).map(|index| index as f32 * 2.0 + 7.0).collect();
    assert_eq!(texels(&gpu, &textures, image), expected);
}

#[test]
fn a_storage_texture_no_write_names_takes_the_script_render_texture() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut modules = ShaderModuleStore::new();
    let (mut shaders, shader) = load(&gpu, &mut modules);
    let mut textures = TextureStore::new();
    let mut images = RuntimeRenderTextureRegistry::new();
    let image = images.create(SIDE, SIDE, TextureFormat::R32Float).unwrap();
    let color = images
        .ensure_gpu_target(image, &gpu, &mut textures)
        .unwrap()
        .color_texture;
    let image_input = shaders.input(shader, "image").unwrap();
    assert_eq!(
        shaders.set_storage_texture_binding(shader, image_input, Some((image, TextureFormat::R32Float, 1))),
        Ok(())
    );
    let world = bridge_world(modules, shaders, images);
    let mask = storage_texture(&gpu, &mut textures);

    run_graph(&gpu, &mut textures, &world, shader, &[("mask", mask)]);

    assert_eq!(texels(&gpu, &textures, color), written(0.5));
    assert_eq!(texels(&gpu, &textures, mask), written(100.0));
}

#[test]
fn bound_texture_asset_shows_its_pixels_to_the_kernel_uploads_once_and_releases_with_shader() {
    use acacia_app::App;
    use acacia_core::AssetId;
    use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};
    use acacia_gpu::{ComputeDispatchQueue, ComputeDispatchSize, GpuComputePlugin, GpuPlugin, PendingDispatch};
    use acacia_image::{ATEX_MAGIC, ATEX_VERSION, ImageFormat, ImageLoader, Texture};
    use acacia_loader::catalog::TOML_CATALOG_SCHEMA;
    use acacia_loader::{AssetServer, TomlCatalog};
    use acacia_runtime::compute_bridge::install_compute_texture_resolve_system;

    const ASSET_TO_STORAGE: &str = "
var src: texture_2d<f32>;
var dst: texture_storage_2d<r32float, write>;

@compute @workgroup_size(4, 4, 1)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let px = textureLoad(src, vec2<i32>(id.xy), 0);
    textureStore(dst, vec2<i32>(id.xy), vec4<f32>(px.r * 255.0, 0.0, 0.0, 1.0));
}
";

    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut app = App::new();
    GpuPlugin::insert_device(&mut app, gpu.clone());
    app.add_plugin(GpuComputePlugin);
    install_compute_texture_resolve_system(&mut app);

    let id = AssetId::new();
    let mut server = AssetServer::new();
    server.register_loader(ImageLoader);
    let toml = format!(
        "schema = {TOML_CATALOG_SCHEMA}\n[[groups]]\nid = 1\nfile = \"group.bin\"\ncompression = \"none\"\n\
         [[entries]]\nasset_id = \"{id}\"\ntype_name = \"{}\"\n\
         content_group = 1\noffset = 0\ncompressed_size = 0\nuncompressed_size = 0\n\
         keys = [\"project://assets/{id}.atex\"]\n",
        <Texture as acacia_core::Asset>::TYPE_NAME
    );
    server.add_catalog(TomlCatalog::from_toml(&toml).unwrap());
    app.add_resource(server);

    let shader = app
        .world
        .resource_scope::<ComputeShaderRegistry, _>(|world, mut shaders| {
            let mut modules = world.resource_mut::<ShaderModuleStore>();
            shaders
                .load_package(compute_package(&gpu, ASSET_TO_STORAGE), &gpu, &mut modules)
                .unwrap()
        })
        .unwrap();
    let output = app
        .world
        .resource_mut::<RuntimeRenderTextureRegistry>()
        .create(SIDE, SIDE, TextureFormat::R32Float)
        .unwrap();
    let asset_ref = texture_ref_from_parts(TextureRefParts::Texture(id));
    let (kernel, src_input, dst_input) = {
        let shaders = app.world.resource::<ComputeShaderRegistry>();
        (
            shaders.kernel(shader, "main").unwrap(),
            shaders.input(shader, "src").unwrap(),
            shaders.input(shader, "dst").unwrap(),
        )
    };
    {
        let mut shaders = app.world.resource_mut::<ComputeShaderRegistry>();
        assert_eq!(shaders.set_texture_binding(shader, src_input, asset_ref), Ok(()));
        assert_eq!(
            shaders.set_storage_texture_binding(shader, dst_input, Some((output, TextureFormat::R32Float, 1))),
            Ok(())
        );
    }

    let make_atex = |step: u8| {
        let mut data = Vec::with_capacity((SIDE * SIDE * 4) as usize);
        for i in 0..SIDE * SIDE {
            data.extend_from_slice(&[(i as u8).wrapping_mul(step), 0, 0, 255]);
        }
        let mut atex = Vec::new();
        atex.extend_from_slice(ATEX_MAGIC);
        atex.extend_from_slice(&ATEX_VERSION.to_le_bytes());
        atex.extend_from_slice(&SIDE.to_le_bytes());
        atex.extend_from_slice(&SIDE.to_le_bytes());
        atex.extend_from_slice(&ImageFormat::Rgba8.stable_id().to_le_bytes());
        atex.extend_from_slice(&1u32.to_le_bytes());
        atex.extend_from_slice(&(data.len() as u32).to_le_bytes());
        atex.extend_from_slice(&data);
        atex
    };

    let second_id = AssetId::new();
    {
        let second_toml = format!(
            "schema = {TOML_CATALOG_SCHEMA}\n[[groups]]\nid = 1\nfile = \"group.bin\"\ncompression = \"none\"\n\
             [[entries]]\nasset_id = \"{second_id}\"\ntype_name = \"{}\"\n\
             content_group = 1\noffset = 0\ncompressed_size = 0\nuncompressed_size = 0\n\
             keys = [\"project://assets/{second_id}.atex\"]\n",
            <Texture as acacia_core::Asset>::TYPE_NAME
        );
        app.world
            .resource_mut::<AssetServer>()
            .add_catalog(TomlCatalog::from_toml(&second_toml).unwrap());
    }

    let _loaded = app
        .world
        .resource_mut::<AssetServer>()
        .load_from_bytes::<Texture>(id, &make_atex(10));
    app.world.resource_mut::<ComputeDispatchQueue>().push(PendingDispatch {
        shader_handle: shader,
        kernel,
        size: ComputeDispatchSize::Groups([1, 1, 1]),
    });
    app.update();

    let uploaded = app
        .world
        .resource::<ComputeShaderRegistry>()
        .get(shader)
        .unwrap()
        .texture_bindings
        .get("src")
        .unwrap()
        .resolved
        .expect("asset texture resolved");
    let color = acacia_gpu::engine::RuntimeRenderTextureState::of(
        app.world
            .resource::<RuntimeRenderTextureRegistry>()
            .get(output)
            .unwrap(),
    )
    .color_texture
    .unwrap();
    let expected: Vec<f32> = (0..SIDE * SIDE).map(|i| (i * 10) as f32).collect();
    let got = texels(&gpu, &app.world.resource::<TextureStore>(), color);
    for (a, b) in got.iter().zip(&expected) {
        assert!((a - b).abs() < 1e-2, "got {got:?}, expected {expected:?}");
    }

    app.update();
    assert_eq!(
        app.world
            .resource::<ComputeShaderRegistry>()
            .get(shader)
            .unwrap()
            .texture_bindings
            .get("src")
            .unwrap()
            .resolved,
        Some(uploaded),
        "asset texture must upload once across frames"
    );

    let _loaded_second = app
        .world
        .resource_mut::<AssetServer>()
        .load_from_bytes::<Texture>(second_id, &make_atex(5));
    assert_eq!(
        app.world.resource_mut::<ComputeShaderRegistry>().set_texture_binding(
            shader,
            src_input,
            texture_ref_from_parts(TextureRefParts::Texture(second_id))
        ),
        Ok(())
    );
    app.world.resource_mut::<ComputeDispatchQueue>().push(PendingDispatch {
        shader_handle: shader,
        kernel,
        size: ComputeDispatchSize::Groups([1, 1, 1]),
    });
    app.update();
    let second_uploaded = app
        .world
        .resource::<ComputeShaderRegistry>()
        .get(shader)
        .unwrap()
        .texture_bindings
        .get("src")
        .unwrap()
        .resolved
        .expect("replacement asset texture resolved");
    assert_ne!(uploaded, second_uploaded);
    assert!(app.world.resource::<TextureStore>().texture(uploaded).is_err());
    let expected_second: Vec<f32> = (0..SIDE * SIDE).map(|i| (i * 5) as f32).collect();
    let got_second = texels(&gpu, &app.world.resource::<TextureStore>(), color);
    for (a, b) in got_second.iter().zip(&expected_second) {
        assert!((a - b).abs() < 1e-2, "got {got_second:?}, expected {expected_second:?}");
    }

    app.world
        .resource::<ComputeShaderRegistry>()
        .dropped_handles()
        .push(shader);
    app.update();
    assert!(app.world.resource::<TextureStore>().texture(second_uploaded).is_err());
}

#[test]
fn a_live_shader_runs_the_next_version_of_its_asset_with_the_handles_and_inputs_it_had() {
    use std::sync::Arc;

    use acacia_app::App;
    use acacia_core::AssetId;
    use acacia_gpu::{ComputeDispatchQueue, ComputeDispatchSize, GpuComputePlugin, GpuPlugin, PendingDispatch};
    use acacia_loader::AssetServer;
    use acacia_node::ScenePreparers;
    use acacia_runtime::compute_bridge::install_compute_shader_reload;
    use acacia_shader::engine::{encode_shader, shader_compute_package};
    use acacia_shader::{Shader, ShaderLoader, ShaderVariantCache};

    use crate::compute_kernel::compute_library;

    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let source = |offset: &str| {
        format!(
            "
var image: texture_storage_2d<r32float, write>;

@compute @workgroup_size(4, 4, 1)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {{
    let index = f32(id.x + 4u * id.y);
    textureStore(image, vec2<i32>(id.xy), vec4<f32>(index + {offset}, 0.0, 0.0, 1.0));
}}
"
        )
    };
    let (first, asset) = compute_library(&gpu, &source("0.5"));
    let package = shader_compute_package(&asset, &first).unwrap();

    let mut app = App::new();
    GpuPlugin::insert_device(&mut app, gpu.clone());
    app.add_plugin(GpuComputePlugin);
    install_compute_shader_reload(&mut app.world);
    app.add_resource(ShaderVariantCache::new(Arc::new(first)));
    let id = AssetId::new();
    let mut server = AssetServer::new();
    server.register_loader(ShaderLoader);
    let _loaded = server.load_from_bytes::<Shader>(id, &encode_shader(&asset).unwrap());
    app.add_resource(server);

    let shader = app
        .world
        .resource_scope::<ComputeShaderRegistry, _>(|world, mut shaders| {
            let mut modules = world.resource_mut::<ShaderModuleStore>();
            let shader = shaders.load_package(package, &gpu, &mut modules).unwrap();
            shaders.set_source(shader, id);
            shader
        })
        .unwrap();
    let output = app
        .world
        .resource_mut::<RuntimeRenderTextureRegistry>()
        .create(SIDE, SIDE, TextureFormat::R32Float)
        .unwrap();
    let kernel = {
        let mut shaders = app.world.resource_mut::<ComputeShaderRegistry>();
        let image = shaders.input(shader, "image").unwrap();
        assert_eq!(
            shaders.set_storage_texture_binding(shader, image, Some((output, TextureFormat::R32Float, 1))),
            Ok(())
        );
        shaders.kernel(shader, "main").unwrap()
    };
    let run = |app: &mut App| {
        app.world.resource_mut::<ComputeDispatchQueue>().push(PendingDispatch {
            shader_handle: shader,
            kernel,
            size: ComputeDispatchSize::Groups([1, 1, 1]),
        });
        app.update();
        let color = acacia_gpu::engine::RuntimeRenderTextureState::of(
            app.world
                .resource::<RuntimeRenderTextureRegistry>()
                .get(output)
                .unwrap(),
        )
        .color_texture
        .unwrap();
        texels(&gpu, &app.world.resource::<TextureStore>(), color)
    };
    let module = |app: &App| {
        app.world
            .resource::<ComputeShaderRegistry>()
            .get(shader)
            .unwrap()
            .module
    };
    assert_eq!(run(&mut app), written(0.5));

    let loaded = module(&app);
    ScenePreparers::prepare(&mut app.world).unwrap();
    assert_eq!(module(&app), loaded, "the same package is not loaded again");

    let (second, _) = compute_library(&gpu, &source("100.0"));
    app.world
        .resource_mut::<ShaderVariantCache>()
        .replace_library(Arc::new(second), None, None);
    ScenePreparers::prepare(&mut app.world).unwrap();
    assert_eq!(run(&mut app), written(100.0));

    app.world.resource_mut::<ShaderVariantCache>().replace_library(
        Arc::new(acacia_shader::ShaderLibrary::new()),
        None,
        None,
    );
    ScenePreparers::prepare(&mut app.world).unwrap();
    assert_eq!(
        run(&mut app),
        written(100.0),
        "a shader without a next package keeps its own"
    );
}
