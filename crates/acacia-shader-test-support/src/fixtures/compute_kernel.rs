//! A project compute shader baked for the test device, and the texels it wrote.

use std::time::{Duration, Instant};

use acacia_gpu::{ComputeShaderPackage, GpuDevice, GpuTextureId, ReadbackRegistry, ReadbackStatus, TextureStore};
use acacia_shader_aot::{ProjectShaderSource, build_player_shader_library};
use acacia_shader_test_support::shader_backend;

/// The width and height of the textures the kernels write.
pub(crate) const SIDE: u32 = 4;

/// Bakes `source` as a project compute shader for `gpu`'s backend.
pub(crate) fn compute_package(gpu: &GpuDevice, source: &str) -> ComputeShaderPackage {
    let project = [ProjectShaderSource {
        library_key: "project://storage_write".to_string(),
        virtual_path: "assets/shaders/storage_write.wgsl".to_string(),
        source: source.to_string(),
    }];
    let (library, built) =
        build_player_shader_library(&[], &project, &[], &[shader_backend(gpu)], None, &|| false).unwrap();
    let asset = built[0].asset.as_ref().unwrap();
    acacia_shader::engine::shader_compute_package(asset, &library).unwrap()
}

/// The values of an `R32Float` texture of `SIDE` by `SIDE` texels.
pub(crate) fn texels(gpu: &GpuDevice, textures: &TextureStore, texture: GpuTextureId) -> Vec<f32> {
    let mut readbacks = ReadbackRegistry::new();
    let request = readbacks.request_gpu_texture(gpu, textures.texture(texture).unwrap(), (SIDE, SIDE), 4, false);
    let deadline = Instant::now() + Duration::from_secs(30);
    while readbacks.poll(request, Some(gpu)) == Some(ReadbackStatus::Pending) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(readbacks.status(request), Some(ReadbackStatus::Done));
    readbacks
        .get_data(request)
        .unwrap()
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&bytes| f32::from_le_bytes(bytes))
        .collect()
}
