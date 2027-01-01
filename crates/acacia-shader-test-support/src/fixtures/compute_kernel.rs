//! A project compute shader baked for the test device, and the texels it wrote.

use acacia_gpu::{ComputeShaderPackage, GpuDevice, GpuTextureId, TextureStore, read_texture_rgba8};
use acacia_shader::{Shader, ShaderLibrary};
use acacia_shader_aot::{ProjectShaderSource, build_player_shader_library};
use acacia_shader_test_support::shader_backend;

/// The width and height of the textures the kernels write.
pub(crate) const SIDE: u32 = 4;

/// Bakes `source` as a project compute shader for `gpu`'s backend: the
/// library that holds it, and its asset.
pub(crate) fn compute_library(gpu: &GpuDevice, source: &str) -> (ShaderLibrary, Shader) {
    let project = [ProjectShaderSource {
        surface: None,
        library_key: "project://storage_write".to_string(),
        virtual_path: "assets/shaders/storage_write.wgsl".to_string(),
        source: source.to_string(),
    }];
    let (library, mut built) =
        build_player_shader_library(&[], &project, &[], &[shader_backend(gpu)], None, &|| false).unwrap();
    (library, built.remove(0).asset.unwrap())
}

/// The package of `source`, baked as a project compute shader for `gpu`'s
/// backend.
pub(crate) fn compute_package(gpu: &GpuDevice, source: &str) -> ComputeShaderPackage {
    let (library, asset) = compute_library(gpu, source);
    acacia_shader::engine::shader_compute_package(&asset, &library).unwrap()
}

/// The values of an `R32Float` texture of `SIDE` by `SIDE` texels.
pub(crate) fn texels(gpu: &GpuDevice, textures: &TextureStore, texture: GpuTextureId) -> Vec<f32> {
    let bytes = pollster::block_on(read_texture_rgba8(gpu, textures.texture(texture).unwrap(), SIDE, SIDE));
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&bytes| f32::from_le_bytes(bytes))
        .collect()
}
