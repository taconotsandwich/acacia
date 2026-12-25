use acacia_gpu::{ComputeBufferType, RenderTextureRegistry, TextureReadbackQueue};
use acacia_rendering_script::{RenderTexture, RenderTextureDescriptor};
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
fn request_texture_reports_a_world_without_a_readback_queue() {
    let mut harness = ScriptHarness::new();
    harness.insert_resource(RenderTextureRegistry::new());
    let node = harness.spawn();
    harness.ctx(node, |ctx| {
        let texture = RenderTexture::new(ctx, RenderTextureDescriptor::ldr(4, 4)).unwrap();

        assert_eq!(
            AsyncGpuReadback::request_texture(ctx, &texture).err(),
            Some(ComputeBufferError::MissingResource("TextureReadbackQueue"))
        );
    });
}

#[test]
fn request_texture_queues_without_a_gpu_device_or_submission() {
    let mut harness = ScriptHarness::new();
    harness.insert_resource(RenderTextureRegistry::new());
    harness.insert_resource(TextureReadbackQueue::new());
    let node = harness.spawn();

    let request = harness.ctx(node, |ctx| {
        let texture = RenderTexture::new(ctx, RenderTextureDescriptor::ldr(4, 4)).unwrap();
        let request = AsyncGpuReadback::request_texture(ctx, &texture).unwrap();
        assert_eq!(ctx.resource::<TextureReadbackQueue>().unwrap().len(), 1);
        assert!(!request.done());
        assert!(!request.has_error());
        assert!(request.get_data().is_none());
        request
    });

    assert!(!request.done());
    assert!(!request.has_error());
    assert!(request.get_data().is_none());
}
