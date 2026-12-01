#![forbid(unsafe_code)]

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex, OnceLock},
};

use acacia_core::ShaderBackend;
use acacia_core::{Asset, AssetId};
use acacia_ecs::World;
use acacia_gpu::{GpuDevice, GpuTextureId, TextureStore};
use acacia_loader::Handle;
use acacia_render::{RenderFeature, RenderGraph};
use acacia_rhi::{TextureDescriptor, TextureFormat};
use acacia_shader::ShaderLibrary;
use acacia_shader_aot::build_shader_library;
use acacia_shader_groups::{CrateRegistry, ShaderRegistry};

pub mod corpus;
pub mod emission;
pub mod light_layout;
pub mod reachability;

type SharedLibraryKey = (ShaderBackend, Vec<(&'static str, usize, usize)>);
type SharedLibrarySlot = Arc<OnceLock<Arc<ShaderLibrary>>>;

pub const SIZE: u32 = 64;

pub fn shared_library(registry: &ShaderRegistry, backend: ShaderBackend) -> Arc<ShaderLibrary> {
    static LIBRARIES: Mutex<BTreeMap<SharedLibraryKey, SharedLibrarySlot>> = Mutex::new(BTreeMap::new());
    let names = registry
        .registries
        .iter()
        .map(|(name, sets)| (*name, sets.as_ptr() as usize, sets.len()))
        .collect();
    let slot = Arc::clone(LIBRARIES.lock().unwrap().entry((backend, names)).or_default());
    Arc::clone(slot.get_or_init(|| Arc::new(build_shader_library(&registry.registries, &[backend]).unwrap())))
}

pub fn loaded<T: Asset>(value: T) -> Handle<T> {
    let handle = Handle::new(AssetId::new());
    handle.set_loading();
    handle.set_loaded(value);
    handle
}

pub fn shader_backend(gpu: &GpuDevice) -> ShaderBackend {
    match gpu.backend().id {
        acacia_rhi::BackendId::METAL => ShaderBackend::Metal,
        acacia_rhi::BackendId::WGPU => ShaderBackend::Wgpu,
        acacia_rhi::BackendId::VULKAN => ShaderBackend::Ash,
        backend => panic!("unsupported fixture backend: {backend:?}"),
    }
}

pub fn texture(gpu: &GpuDevice, textures: &mut TextureStore, format: TextureFormat) -> GpuTextureId {
    textures.create(
        gpu,
        &TextureDescriptor::new(
            acacia_rhi::Extent3d {
                width: SIZE,
                height: SIZE,
                depth_or_array_layers: 1,
            },
            acacia_rhi::TextureDimension::D2,
            format,
            acacia_rhi::TextureUsages::RENDER_ATTACHMENT
                | acacia_rhi::TextureUsages::TEXTURE_BINDING
                | acacia_rhi::TextureUsages::COPY_SRC
                | acacia_rhi::TextureUsages::COPY_DST,
        )
        .with_label("render2d_frame_fixture"),
    )
}

pub fn portable_gpu() -> Option<GpuDevice> {
    static GPU: acacia_gpu_test_support::GpuTestHarness = acacia_gpu_test_support::GpuTestHarness::new();
    GPU.get_or_probe(|| {
        GpuDevice::new_with_backend_factory(
            None,
            &acacia_gpu_test_support::gpu_test_graphics_config(),
            "portable-wgpu",
            Arc::new(acacia_rhi_wgpu::WgpuBackendFactory::new()),
        )
    })
}

pub struct ResolveFeature;

impl RenderFeature for ResolveFeature {
    fn id(&self) -> &'static str {
        "test::resolve"
    }

    fn name(&self) -> &str {
        "Resolve"
    }

    fn build(&self, _graph: &mut RenderGraph, _world: &World) {}

    fn jitter(&self) -> bool {
        true
    }
}

pub fn threadgroup_argument_count(source: &str, symbol: &str) -> usize {
    source
        .split_once(&format!("kernel void {symbol}("))
        .expect("emitted compute entry point")
        .1
        .split_once(") {")
        .expect("entry point signature")
        .0
        .lines()
        .filter(|line| {
            line.trim()
                .trim_start_matches(',')
                .trim_start()
                .starts_with("threadgroup ")
        })
        .count()
}

pub fn set_names(registries: &[CrateRegistry]) -> BTreeSet<&'static str> {
    registries
        .iter()
        .flat_map(|(_, sets)| sets.iter().map(|set| set.name))
        .collect()
}

pub fn variant_count(registries: &[CrateRegistry]) -> usize {
    registries
        .iter()
        .flat_map(|(_, sets)| sets.iter())
        .map(|set| set.define_sets.len())
        .sum()
}

#[cfg(test)]
mod tests;
