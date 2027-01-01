use acacia_gpu::{BufferReadbackQueue, RuntimeRenderTextureRegistry, TextureReadbackQueue};
use acacia_rendering_script::{RenderTextureDescriptor, RuntimeRenderTexture};
use acacia_script_host::test_harness::ScriptHarness;

use super::*;

#[test]
fn request_buffer_reports_a_world_without_a_readback_queue() {
    let mut harness = ScriptHarness::new();
    harness.insert_resource(ComputeBufferRegistry::new());
    let node = harness.spawn();
    harness.ctx(node, |ctx| {
        let buffer = ComputeBuffer::new(ctx, 1, 4).unwrap();

        assert_eq!(
            AsyncGpuReadback::request_buffer(ctx, &buffer).err(),
            Some(ReadbackError::ReadbackUnavailable)
        );
    });
}

#[test]
fn request_buffer_queues_without_a_gpu_device_or_submission_and_refuses_dead_handles() {
    let mut harness = ScriptHarness::new();
    harness.insert_resource(ComputeBufferRegistry::new());
    harness.insert_resource(BufferReadbackQueue::new());
    let node = harness.spawn();

    let request = harness.ctx(node, |ctx| {
        let buffer = ComputeBuffer::new(ctx, 1, 4).unwrap();
        let request = AsyncGpuReadback::request_buffer(ctx, &buffer).unwrap();
        assert_eq!(ctx.resource::<BufferReadbackQueue>().unwrap().len(), 1);
        assert!(!request.done());
        assert_eq!(request.error(), None);
        assert_eq!(request.get_data(), Err(ReadbackError::NotReady));

        assert!(
            ctx.resource_mut::<ComputeBufferRegistry>()
                .unwrap()
                .destroy(buffer.handle())
        );
        assert_eq!(
            AsyncGpuReadback::request_buffer(ctx, &buffer).err(),
            Some(ReadbackError::SourceDestroyed)
        );
        request
    });

    assert!(!request.done());
    assert_eq!(request.error(), None);
    assert_eq!(request.get_data(), Err(ReadbackError::NotReady));
}

#[test]
fn request_texture_reports_a_world_without_a_readback_queue() {
    let mut harness = ScriptHarness::new();
    harness.insert_resource(RuntimeRenderTextureRegistry::new());
    let node = harness.spawn();
    harness.ctx(node, |ctx| {
        let texture = RuntimeRenderTexture::new(ctx, RenderTextureDescriptor::ldr(4, 4)).unwrap();

        assert_eq!(
            AsyncGpuReadback::request_texture(ctx, &texture).err(),
            Some(ReadbackError::ReadbackUnavailable)
        );
    });
}

#[test]
fn request_texture_refuses_a_texture_it_cannot_read_at_once() {
    use acacia_gpu::engine::RuntimeRenderTextureState;

    let mut harness = ScriptHarness::new();
    harness.insert_resource(RuntimeRenderTextureRegistry::new());
    harness.insert_resource(TextureReadbackQueue::new());
    let node = harness.spawn();
    harness.ctx(node, |ctx| {
        let texture = RuntimeRenderTexture::new(ctx, RenderTextureDescriptor::ldr(4, 4)).unwrap();
        let handle = runtime_render_texture_handle(&texture);
        let mut textures = ctx.resource_mut::<RuntimeRenderTextureRegistry>().unwrap();
        RuntimeRenderTextureState::of_mut(textures.get_mut(handle).unwrap()).sample_count = 4;
        drop(textures);
        assert_eq!(
            AsyncGpuReadback::request_texture(ctx, &texture).err(),
            Some(ReadbackError::MultisampledTexture)
        );

        assert!(
            ctx.resource_mut::<RuntimeRenderTextureRegistry>()
                .unwrap()
                .destroy(handle)
        );
        assert_eq!(
            AsyncGpuReadback::request_texture(ctx, &texture).err(),
            Some(ReadbackError::SourceDestroyed)
        );
        assert!(ctx.resource::<TextureReadbackQueue>().unwrap().is_empty());
    });
}

#[test]
fn request_texture_queues_without_a_gpu_device_or_submission() {
    let mut harness = ScriptHarness::new();
    harness.insert_resource(RuntimeRenderTextureRegistry::new());
    harness.insert_resource(TextureReadbackQueue::new());
    let node = harness.spawn();

    let request = harness.ctx(node, |ctx| {
        let texture = RuntimeRenderTexture::new(ctx, RenderTextureDescriptor::ldr(4, 4)).unwrap();
        let request = AsyncGpuReadback::request_texture(ctx, &texture).unwrap();
        assert_eq!(ctx.resource::<TextureReadbackQueue>().unwrap().len(), 1);
        assert!(!request.done());
        assert_eq!(request.error(), None);
        assert_eq!(request.get_data(), Err(ReadbackError::NotReady));
        request
    });

    assert!(!request.done());
    assert_eq!(request.error(), None);
    assert_eq!(request.get_data(), Err(ReadbackError::NotReady));
}

#[test]
fn declared_access_script_queues_buffer_and_texture_readbacks() {
    use std::sync::Arc;

    use acacia_script_rs::script::{Update, script};

    #[script(access(call_write(ComputeBuffer, RuntimeRenderTexture, AsyncGpuReadback)))]
    #[derive(Clone, Default)]
    struct ReadbackRequester {
        buffer_req: Option<Arc<GpuReadbackRequest>>,
        texture_req: Option<Arc<GpuReadbackRequest>>,
    }

    impl Update for ReadbackRequester {
        fn update(&mut self, cx: &mut ScriptCtx) {
            let buffer = ComputeBuffer::new(cx, 1, 4).unwrap();
            let texture = RuntimeRenderTexture::new(cx, RenderTextureDescriptor::ldr(4, 4)).unwrap();
            self.buffer_req = Some(Arc::new(AsyncGpuReadback::request_buffer(cx, &buffer).unwrap()));
            self.texture_req = Some(Arc::new(AsyncGpuReadback::request_texture(cx, &texture).unwrap()));
        }
    }

    let mut harness = ScriptHarness::new();
    harness.insert_resource(ComputeBufferRegistry::new());
    harness.insert_resource(RuntimeRenderTextureRegistry::new());
    harness.insert_resource(BufferReadbackQueue::new());
    harness.insert_resource(TextureReadbackQueue::new());
    let node = harness.spawn();
    harness.attach(node, ReadbackRequester::default());

    harness.update();

    harness.ctx(node, |ctx| {
        assert_eq!(ctx.resource::<BufferReadbackQueue>().unwrap().len(), 1);
        assert_eq!(ctx.resource::<TextureReadbackQueue>().unwrap().len(), 1);
    });
}
