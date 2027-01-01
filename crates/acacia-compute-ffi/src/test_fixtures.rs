//! Native half of the managed compute texture binding tests: registers a
//! compute shader package with sampled and storage texture layouts in the
//! pinned test world, without needing a GPU device. Built only with
//! `test-fixtures`, which `.config/just/managed-native-ffi` turns on through
//! `acacia-runtime`, so no shipped runtime exports it.

use std::sync::Arc;

use acacia_gpu::TextureFormat;
use acacia_gpu::api::{ShaderArtifactPackage, ShaderEntryPoint};
use acacia_gpu::compute_buffer::ComputeBufferRegistry;
use acacia_gpu::compute_shader::dispatch::ComputeDispatchQueue;
use acacia_gpu::compute_shader::{
    ComputeKernelDescriptor, ComputeShaderMetadata, ComputeShaderPackage, ComputeShaderRegistry,
    ComputeStorageTextureLayout, ComputeTextureLayout,
};
use acacia_gpu::engine::texture_format_from_u8;
use acacia_gpu::runtime_render_texture::RuntimeRenderTextureRegistry;
use acacia_gpu::runtime_texture::RuntimeTextureRegistry;
use acacia_rhi::{
    ArtifactFormatId, BackendId, ShaderArtifact, ShaderDescriptor, ShaderEntryPointId, ShaderStage, TextureSampleClass,
};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world;

/// Ensure the pinned test world has compute and texture registries and
/// register a test compute shader with one kernel `"main"` reading sampled
/// texture `"source"` (binding 0) and writing `Rgba16Float` storage texture
/// `"target"` (binding 1). Returns the shader handle, or 0 on error.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_compute_shader_install() -> u64 {
    acacia_ffi_abi::guard(|| {
        match write_world(|world| {
            if world.get_resource::<ComputeShaderRegistry>().is_none() {
                world.insert_resource(ComputeShaderRegistry::new());
            }
            if world.get_resource::<ComputeBufferRegistry>().is_none() {
                world.insert_resource(ComputeBufferRegistry::new());
            }
            if world.get_resource::<ComputeDispatchQueue>().is_none() {
                world.insert_resource(ComputeDispatchQueue::new());
            }
            if world.get_resource::<RuntimeTextureRegistry>().is_none() {
                world.insert_resource(RuntimeTextureRegistry::new());
            }
            if world.get_resource::<RuntimeRenderTextureRegistry>().is_none() {
                world.insert_resource(RuntimeRenderTextureRegistry::new());
            }
            let shader = ShaderArtifactPackage::new(
                vec![ShaderDescriptor {
                    label: None,
                    package_digest: [7; 32],
                    artifact_digest: [7; 32],
                    interface_digest: [7; 32],
                    artifact: ShaderArtifact {
                        backend: BackendId::WGPU,
                        format: ArtifactFormatId::new(1).unwrap(),
                        payload: Arc::from([]),
                        backend_abi: Arc::from([]),
                    },
                }],
                vec![ShaderEntryPoint {
                    stage: ShaderStage::Compute,
                    name: "main".to_string(),
                    id: ShaderEntryPointId::new(1, 1).unwrap(),
                }],
                Vec::new(),
            )
            .expect("valid fixture shader artifact");
            let metadata = ComputeShaderMetadata::new(
                vec![ComputeKernelDescriptor {
                    name: "main".to_string(),
                    workgroup_size: [1, 1, 1],
                    bindings: vec![0, 1],
                }],
                Vec::new(),
                Vec::new(),
                Vec::new(),
                vec![ComputeTextureLayout {
                    name: "source".to_string(),
                    binding: 0,
                    sample_type: TextureSampleClass::Float,
                }],
                vec![ComputeStorageTextureLayout {
                    name: "target".to_string(),
                    binding: 1,
                    format: TextureFormat::Rgba16Float,
                }],
                0,
            )
            .expect("valid fixture compute metadata");
            let package = ComputeShaderPackage::new(shader, metadata).expect("valid fixture compute package");
            world
                .resource_mut::<ComputeShaderRegistry>()
                .register_package(package)
                .value()
        }) {
            Some(handle) => handle,
            None => {
                set_last_error("no world pointer set");
                0
            }
        }
    })
}

/// Create a 4x4 render texture entry with `format` and `sample_count` in the
/// pinned test world's `RuntimeRenderTextureRegistry`. Returns its handle, or 0 on
/// error.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_compute_render_texture_create(format: u8, sample_count: u32) -> u64 {
    acacia_ffi_abi::guard(|| {
        let Some(format) = texture_format_from_u8(format) else {
            set_last_error("unknown texture format");
            return 0;
        };
        match write_world(|world| {
            let Some(mut registry) = world.get_resource_mut::<RuntimeRenderTextureRegistry>() else {
                set_last_error("render texture registry missing");
                return 0;
            };
            match registry.create_checked(4, 4, format, sample_count) {
                Ok(handle) => handle.value(),
                Err(error) => {
                    set_last_error(&error.to_string());
                    0
                }
            }
        }) {
            Some(handle) => handle,
            None => {
                set_last_error("no world pointer set");
                0
            }
        }
    })
}
