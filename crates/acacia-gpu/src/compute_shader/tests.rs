use super::*;
use acacia_rhi::{
    ArtifactFormatId, BackendId, ShaderArtifact, ShaderDescriptor, ShaderEntryPointId, ShaderStage,
};
#[cfg(not(target_os = "macos"))]
use acacia_rhi::{ShaderAbi, ShaderAbiEntry, ShaderStages};
#[cfg(not(target_os = "macos"))]
use acacia_rhi_wgpu::{encode_wgpu_backend_abi, WgpuBackendAbi};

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
    let interface_digest = [3; 32];
    let entries = kernels
        .iter()
        .enumerate()
        .map(|(index, kernel)| crate::api::ShaderEntryPoint {
            stage: ShaderStage::Compute,
            name: kernel.name.clone(),
            id: ShaderEntryPointId::new(91, index as u64 + 1).unwrap(),
        })
        .collect::<Vec<_>>();
    #[cfg(not(target_os = "macos"))]
    let artifact = {
        let abi = WgpuBackendAbi {
            shader: ShaderAbi {
                interface_digest,
                entry_points: entries
                    .iter()
                    .map(|entry| ShaderAbiEntry {
                        id: entry.id,
                        stage: entry.stage,
                        emitted_symbol: entry.name.clone(),
                        extension: (),
                    })
                    .collect(),
            },
            overrides: Vec::new(),
            immediate_data_size: 0,
            immediate_stages: ShaderStages::empty(),
        };
        ShaderDescriptor {
            label: Some("baked compute test".to_string()),
            package_digest: [1; 32],
            artifact_digest: [2; 32],
            interface_digest,
            artifact: ShaderArtifact {
                backend: BackendId::WGPU,
                format: ArtifactFormatId::WGPU_WGSL,
                payload: source.as_bytes().into(),
                backend_abi: encode_wgpu_backend_abi(&abi).unwrap().into(),
            },
        }
    };
    #[cfg(target_os = "macos")]
    let artifact = ShaderDescriptor {
        label: Some("baked compute metadata test".to_string()),
        package_digest: [1; 32],
        artifact_digest: [2; 32],
        interface_digest,
        artifact: ShaderArtifact {
            backend: BackendId::METAL,
            format: ArtifactFormatId::METAL_LIBRARY,
            payload: source.as_bytes().into(),
            backend_abi: Vec::<u8>::new().into(),
        },
    };
    let shader = ShaderArtifactPackage::new(vec![artifact], entries, Vec::new()).unwrap();
    ComputeShaderPackage::new(
        shader,
        kernels,
        uniforms,
        storage_buffers,
        uniform_buffers,
        textures,
        uniform_size,
    )
    .unwrap()
}

fn kernel(name: &str, workgroup_size: [u32; 3], bindings: &[u32]) -> ComputeKernelDescriptor {
    ComputeKernelDescriptor {
        name: name.to_string(),
        workgroup_size,
        bindings: bindings.to_vec(),
    }
}

include!("tests/dispatch.rs");
include!("tests/registry.rs");
