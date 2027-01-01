use super::dispatch::{
    ComputeDispatchContext, ComputeDispatchQueue, ComputeDispatchSize, GraphComputeOverrides, PendingDispatch,
    check_indirect_arguments, execute_compute_dispatches, record_compute_dispatch_into_pass,
};
use super::*;
use crate::compute_buffer::ComputeBufferRegistry;
use crate::runtime_render_texture::RuntimeRenderTextureRegistry;
use crate::runtime_texture::RuntimeTextureRegistry;
use crate::{SamplerCache, ShaderArtifactPackage, TextureStore};
use acacia_rhi::{
    ArtifactFormatId, BackendId, ShaderArtifact, ShaderDescriptor, ShaderEntryPointId, ShaderStage, TextureSampleClass,
};
mod fixtures;
mod reload;
mod sources;

struct BakedFixture {
    name: &'static str,
    package_digest: [u8; 32],
    interface_digest: [u8; 32],
    entries: &'static [(&'static str, u64, u64)],
    artifacts: &'static [BakedArtifact],
}

struct BakedArtifact {
    backend: u64,
    format: u64,
    artifact_digest: [u8; 32],
    payload: std::ops::Range<usize>,
    backend_abi: std::ops::Range<usize>,
}

#[allow(clippy::too_many_arguments)]
fn baked_compute_package(
    source: &str,
    kernels: Vec<ComputeKernelDescriptor>,
    uniforms: Vec<ComputeUniformField>,
    storage_buffers: Vec<ComputeStorageBufferLayout>,
    uniform_buffers: Vec<ComputeUniformLayout>,
    textures: Vec<ComputeTextureLayout>,
    uniform_size: usize,
) -> ComputeShaderPackage {
    let name = sources::FIXTURES
        .iter()
        .find_map(|&(name, wgsl)| (wgsl == source).then_some(name))
        .expect("compute source must have a baked fixture");
    let fixture = fixtures::FIXTURES
        .iter()
        .find(|fixture| fixture.name == name)
        .expect("compute fixture must be generated");
    let backend = crate::linked_backend(crate::GraphicsConfig::default().backend).unwrap();
    let baked = fixture
        .artifacts
        .iter()
        .find(|artifact| artifact.backend == backend.id.value())
        .expect("compute fixture must contain the linked backend");
    let artifact = ShaderDescriptor {
        label: Some(name.to_string()),
        package_digest: fixture.package_digest,
        artifact_digest: baked.artifact_digest,
        interface_digest: fixture.interface_digest,
        artifact: ShaderArtifact {
            backend: BackendId::new(baked.backend).unwrap(),
            format: ArtifactFormatId::new(baked.format).unwrap(),
            payload: (&fixtures::BYTES[baked.payload.clone()]).into(),
            backend_abi: (&fixtures::BYTES[baked.backend_abi.clone()]).into(),
        },
    };
    let entries = fixture
        .entries
        .iter()
        .map(|&(name, namespace, local)| crate::api::ShaderEntryPoint {
            stage: ShaderStage::Compute,
            name: name.to_string(),
            id: ShaderEntryPointId::new(namespace, local).unwrap(),
        })
        .collect();
    let shader = ShaderArtifactPackage::new(vec![artifact], entries, Vec::new()).unwrap();
    let metadata = ComputeShaderMetadata::new(
        kernels,
        uniforms,
        storage_buffers,
        uniform_buffers,
        textures,
        Vec::new(),
        uniform_size,
    )
    .unwrap();
    ComputeShaderPackage::new(shader, metadata).unwrap()
}

fn kernel(name: &str, workgroup_size: [u32; 3], bindings: &[u32]) -> ComputeKernelDescriptor {
    ComputeKernelDescriptor {
        name: name.to_string(),
        workgroup_size,
        bindings: bindings.to_vec(),
    }
}

include!("dispatch.rs");
include!("registry.rs");
include!("storage_texture.rs");
