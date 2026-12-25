use acacia_gpu::{ComputeBufferType, RenderTextureRegistry, TextureFormat};
use acacia_script_host::test_harness::ScriptHarness;

use super::*;

#[test]
fn request_buffer_reports_a_world_without_a_gpu_device() {
    let mut harness = ScriptHarness::new();
    harness.insert_resource(ComputeBufferRegistry::new());
    harness.insert_resource(BufferStore::new());
    let node = harness.spawn();
    harness.ctx(node, |ctx| {
        let buffer = ComputeBuffer::new(ctx, 1, 4, ComputeBufferType::Default).unwrap();

        assert_eq!(
            AsyncGpuReadback::request_buffer(ctx, &buffer).err(),
            Some(ComputeBufferError::MissingResource("GpuDevice"))
        );
    });
}

#[test]
fn request_texture_refuses_a_render_texture_without_gpu_backing() {
    let mut textures = RenderTextureRegistry::new();
    let handle = textures.create(4, 4, TextureFormat::Rgba8UnormSrgb).unwrap();

    assert!(AsyncGpuReadback::request_texture(textures.get(handle).unwrap()).is_none());
}
