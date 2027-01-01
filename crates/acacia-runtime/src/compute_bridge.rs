//! Bridges `acacia_gpu`'s compute shader and buffer registries into
//! `acacia_render::engine::RenderGraphComputeBridge`.

use std::any::Any;
use std::sync::Arc;

use acacia_app::App;
use acacia_core::engine::{TextureRefParts, texture_ref_parts};
use acacia_core::{AssetState, TextureColorSpace};
use acacia_ecs::{Phase, World};
use acacia_gpu::compute_shader::dispatch::{GraphComputeOverrides, record_compute_dispatch_into_pass};
use acacia_gpu::compute_shader::{ComputeShaderPackage, ComputeShaderStores};
use acacia_gpu::engine::compute_input_to_parts;
use acacia_gpu::{
    BufferStore, ComputeBufferHandle, ComputeBufferRegistry, ComputeInput, ComputeShaderHandle, ComputeShaderRegistry,
    GpuBufferId, GpuDevice, RuntimeRenderTextureRegistry, RuntimeTextureRegistry, ShaderModuleStore, TextureStore,
};
use acacia_loader::AssetServer;
use acacia_render::engine::{
    ComputePassContext, RenderGraphComputeBackend, RenderGraphComputeBridge, RenderGraphComputeInvocation,
    RenderResources, compute_dispatch_shader_bits,
};
use acacia_render::render_texture_asset::RenderTexture;
use acacia_render::{TextureResolveError, resolve_sampled, texture_asset_handle};
use acacia_rendering_ffi::gpu_resources::{GpuResourcesMask, RemovedGpuResources};
use acacia_shader::engine::shader_compute_package;
use acacia_shader::{Shader, ShaderVariantCache};

struct GpuComputeBridgeBackend;

impl RenderGraphComputeBackend for GpuComputeBridgeBackend {
    fn ensure_gpu_buffer(
        &self,
        world: &mut World,
        handle_bits: u64,
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
    ) -> Option<GpuBufferId> {
        let handle = ComputeBufferHandle::from_bits(handle_bits)?;
        let mut registry = world.get_resource_mut::<ComputeBufferRegistry>()?;
        registry.ensure_gpu_buffer(handle, gpu, buffers)
    }

    fn dispatch(
        &self,
        ctx: &mut ComputePassContext<'_>,
        world: &World,
        resources: &RenderResources<'_>,
        invocation: &RenderGraphComputeInvocation<'_>,
    ) {
        let Some(shader_handle) = ComputeShaderHandle::from_bits(compute_dispatch_shader_bits(invocation.desc)) else {
            tracing::warn!("render graph compute dispatch: invalid compute shader handle");
            return;
        };
        let Some(shaders) = world.get_resource::<ComputeShaderRegistry>() else {
            tracing::warn!("render graph compute dispatch: ComputeShaderRegistry unavailable");
            return;
        };
        let Some(shader_modules) = world.get_resource::<ShaderModuleStore>() else {
            tracing::warn!("render graph compute dispatch: ShaderModuleStore unavailable");
            return;
        };
        let compute_buffers = world.get_resource::<ComputeBufferRegistry>();
        let runtime_textures = world.get_resource::<RuntimeTextureRegistry>();
        let runtime_render_textures = world.get_resource::<RuntimeRenderTextureRegistry>();

        let mut buffer_refs: Vec<(String, &acacia_gpu::api::Buffer)> = Vec::new();
        for (idx, &id) in invocation
            .buffer_writes
            .iter()
            .chain(invocation.buffer_reads.iter())
            .enumerate()
        {
            if let Some(buf) = resources.allocations.buffer(id, resources.buffers) {
                buffer_refs.push((format!("buffer_{idx}"), buf));
            }
        }

        let mut texture_refs: Vec<(String, &acacia_gpu::api::TextureView)> = Vec::new();
        for (name, id) in inputs_of_shader(&shaders, shader_handle, &invocation.globals.textures) {
            if let Some(tex_id) = resources.allocations.texture_handle(id)
                && let Ok(view) = resources.textures.view(tex_id)
            {
                texture_refs.push((name, view));
            }
        }
        for (idx, &id) in invocation.texture_reads.iter().enumerate() {
            if let Some(tex_id) = resources.allocations.texture_handle(id)
                && let Ok(view) = resources.textures.view(tex_id)
            {
                texture_refs.push((format!("texture_{idx}"), view));
            }
        }

        let mut storage_texture_refs: Vec<(String, &acacia_gpu::api::TextureView, acacia_rhi::TextureFormat)> =
            Vec::new();
        for (name, id) in invocation.texture_writes {
            if let Some(tex_id) = resources.allocations.texture_handle(*id)
                && let (Ok(view), Ok(format)) = (resources.textures.view(tex_id), resources.textures.format(tex_id))
            {
                storage_texture_refs.push((name.clone(), view, format));
            }
        }

        let floats: Vec<(String, f32)> =
            inputs_of_shader(&shaders, shader_handle, &invocation.globals.floats).collect();
        let vectors: Vec<(String, [f32; 4])> = inputs_of_shader(&shaders, shader_handle, &invocation.globals.vectors)
            .map(|(name, v)| (name, v.to_array()))
            .collect();
        let matrices: Vec<(String, [[f32; 4]; 4])> =
            inputs_of_shader(&shaders, shader_handle, &invocation.globals.matrices)
                .map(|(name, m)| (name, m.to_cols_array_2d()))
                .collect();

        let overrides = GraphComputeOverrides {
            buffers: &buffer_refs,
            textures: &texture_refs,
            storage_textures: &storage_texture_refs,
            floats: &floats,
            vectors: &vectors,
            matrices: &matrices,
        };

        if let Err(error) = record_compute_dispatch_into_pass(
            ctx.pass(),
            resources.gpu,
            &shader_modules,
            &shaders,
            compute_buffers.as_deref(),
            resources.buffers,
            resources.textures,
            runtime_textures.as_deref(),
            runtime_render_textures.as_deref(),
            shader_handle,
            invocation.desc.kernel(),
            [
                invocation.desc.groups_x(),
                invocation.desc.groups_y(),
                invocation.desc.groups_z(),
            ],
            &overrides,
        ) {
            tracing::warn!("render graph compute dispatch failed: {error}");
        }
    }
}

/// The values of `set` whose input is one of shader `handle`, each with the
/// name of that input. A pass may dispatch several shaders, and each dispatch
/// takes the inputs of its own.
fn inputs_of_shader<T: Copy>(
    shaders: &ComputeShaderRegistry,
    handle: ComputeShaderHandle,
    set: &[(ComputeInput, T)],
) -> impl Iterator<Item = (String, T)> {
    set.iter()
        .filter(move |(input, _)| compute_input_to_parts(*input).0 == handle.value())
        .filter_map(|(input, value)| Some((shaders.input_name(*input)?.to_owned(), *value)))
}

/// Install [`RenderGraphComputeBridge`] backed by `acacia_gpu`'s compute registries.
pub fn install_render_graph_compute_bridge(world: &mut World) {
    world.insert_resource(RenderGraphComputeBridge::new(Arc::new(GpuComputeBridgeBackend)));
}

/// Schedule [`resolve_compute_texture_bindings_system`] before `ComputeDispatch`
/// in `Phase::PreRender`.
pub fn install_compute_texture_resolve_system(app: &mut App) {
    app.schedule.add_exclusive_system_to_set(
        Phase::PreRender,
        "ComputeTextureResolve",
        resolve_compute_texture_bindings_system,
    );
    app.schedule
        .configure_set_order(Phase::PreRender, "ComputeTextureResolve", "ComputeDispatch");
}

/// Have live compute shaders take the next version of their shader asset when
/// scene preparation runs, which the editor does after it swaps the shader
/// library.
pub fn install_compute_shader_reload(world: &mut World) {
    acacia_node::ScenePreparers::register(world, |world| {
        reload_compute_shaders(world);
        Ok(())
    });
}

/// Give every live compute shader the package its shader asset names in the
/// shader library, where that is another one than it runs. A shader whose
/// asset has no usable package keeps the one it has.
fn reload_compute_shaders(world: &mut World) {
    let next = next_compute_packages(world);
    if next.is_empty() {
        return;
    }
    let mask = GpuResourcesMask::new()
        .with_gpu(true)
        .with_shader_modules(true)
        .with_bind_groups(true)
        .with_buffers(true)
        .with_pipelines(true);
    let mut gpu_resources = RemovedGpuResources::take(world, mask);
    let (Some(gpu), Some(shader_modules)) = (gpu_resources.gpu.as_ref(), gpu_resources.shader_modules.as_mut()) else {
        return;
    };
    let mut shaders = gpu_resources.world.resource_mut::<ComputeShaderRegistry>();
    for (handle, package) in next {
        let stores = ComputeShaderStores {
            shader_modules: &mut *shader_modules,
            bind_groups: gpu_resources.bind_groups.as_mut(),
            buffers: gpu_resources.buffers.as_mut(),
            pipelines: gpu_resources.pipelines.as_mut(),
        };
        if let Err(error) = shaders.reload_package(handle, package, gpu, stores) {
            tracing::error!("compute shader keeps its old version: {error}");
        }
    }
}

/// The live compute shaders whose asset names another package than they run,
/// each with that package.
fn next_compute_packages(world: &World) -> Vec<(ComputeShaderHandle, ComputeShaderPackage)> {
    let (Some(shaders), Some(server), Some(cache)) = (
        world.get_resource::<ComputeShaderRegistry>(),
        world.get_resource::<AssetServer>(),
        world.get_resource::<ShaderVariantCache>(),
    ) else {
        return Vec::new();
    };
    let mut next = Vec::new();
    for (handle, source) in shaders.sources() {
        // An asset that no script holds any more may be out of memory. Its
        // load is one the editor waits for before it prepares once more.
        let Some(shader) = server.load::<Shader>(source).get() else {
            continue;
        };
        match shader_compute_package(&shader, cache.library()) {
            Ok(package) => {
                if shaders.get(handle).is_some_and(|entry| entry.package != package) {
                    next.push((handle, package));
                }
            }
            Err(error) => tracing::error!("compute shader keeps its old version: {error}"),
        }
    }
    next
}

/// Resolve bound texture asset and render-texture asset references on compute
/// shaders into GPU textures before dispatches run.
///
/// Runtime and render texture bindings need no resolution and never enter the
/// pending list, so frames without pending asset bindings return after one
/// read-only check without marking any resource changed or allocating.
pub fn resolve_compute_texture_bindings_system(world: &mut World) {
    let needs_resolve = world
        .get_resource::<ComputeShaderRegistry>()
        .is_some_and(|shaders| shaders.has_pending_asset_textures());
    if !needs_resolve {
        return;
    }

    let pending = world
        .get_resource::<ComputeShaderRegistry>()
        .map(|shaders| shaders.collect_pending_asset_textures())
        .unwrap_or_default();

    for (handle, name, texture) in pending {
        let resolved = resolve_sampled(world, texture, TextureColorSpace::Linear);
        match resolved {
            Ok(gpu_texture) => {
                let (owns_texture, keepalive) = match texture_ref_parts(texture) {
                    TextureRefParts::Texture(id) => (
                        true,
                        world
                            .get_resource::<AssetServer>()
                            .and_then(|server| texture_asset_handle(&server, id).ok())
                            .map(|h| Arc::new(h) as Arc<dyn Any + Send + Sync>),
                    ),
                    TextureRefParts::RenderTexture(id) => (
                        false,
                        world
                            .get_resource::<AssetServer>()
                            .and_then(|server| server.get_handle::<RenderTexture>(id))
                            .map(|h| Arc::new(h) as Arc<dyn Any + Send + Sync>),
                    ),
                    _ => (false, None),
                };
                let applied = world
                    .get_resource_mut::<ComputeShaderRegistry>()
                    .is_some_and(|mut shaders| {
                        shaders.set_resolved_asset_texture(handle, &name, texture, gpu_texture, owns_texture, keepalive)
                    });
                if !applied
                    && owns_texture
                    && let Some(mut textures) = world.get_resource_mut::<TextureStore>()
                {
                    let _ = textures.destroy(gpu_texture);
                }
            }
            Err(error) => {
                let still_loading = matches!(
                    error,
                    TextureResolveError::AssetNotLoaded {
                        state: AssetState::NotLoaded | AssetState::Loading,
                        ..
                    }
                );
                let keepalive = if still_loading {
                    asset_keepalive(world, texture)
                } else {
                    None
                };
                if let Some(mut shaders) = world.get_resource_mut::<ComputeShaderRegistry>() {
                    shaders.set_asset_texture_error(
                        handle,
                        &name,
                        texture,
                        error.to_string(),
                        !still_loading,
                        keepalive,
                    );
                }
            }
        }
    }
}

fn asset_keepalive(world: &World, texture: acacia_core::TextureRef) -> Option<Arc<dyn Any + Send + Sync>> {
    let server = world.get_resource::<AssetServer>()?;
    match texture_ref_parts(texture) {
        TextureRefParts::Texture(id) => server
            .get_handle::<acacia_image::Texture>(id)
            .map(|h| Arc::new(h) as Arc<dyn Any + Send + Sync>),
        TextureRefParts::RenderTexture(id) => server
            .get_handle::<RenderTexture>(id)
            .map(|h| Arc::new(h) as Arc<dyn Any + Send + Sync>),
        _ => None,
    }
}

#[cfg(test)]
#[path = "tests/compute_bridge.rs"]
mod tests;
