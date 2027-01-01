use std::sync::Arc;

use acacia_gpu::ComputeBufferRegistry;
use acacia_script_host::test_harness::ScriptHarness;
use acacia_script_rs::script::{Update, script};

use super::*;
use crate::script::ComputeBuffer;

fn harness() -> (ScriptHarness, acacia_ecs::Entity) {
    let mut harness = ScriptHarness::new();
    harness.insert_resource(ComputeBufferRegistry::new());
    let node = harness.spawn();
    (harness, node)
}

#[test]
fn new_creates_a_zeroed_registry_buffer_of_the_given_shape() {
    let (mut harness, node) = harness();
    harness.ctx(node, |ctx| {
        let buffer = ComputeBuffer::new(ctx, 3, 4).unwrap();

        assert_eq!(buffer.count(), 3);
        assert_eq!(buffer.stride(), 4);
        assert_eq!(buffer.byte_length(), 12);
        let registry = ctx.resource::<ComputeBufferRegistry>().unwrap();
        let entry = registry.get(buffer.handle()).unwrap();
        assert_eq!((entry.count, entry.stride), (3, 4));
        assert_eq!(entry.data, vec![0; 12]);
    });
}

#[test]
fn new_refuses_empty_buffers_and_worlds_without_compute() {
    let (mut harness, node) = harness();
    harness.ctx(node, |ctx| {
        assert_eq!(
            ComputeBuffer::new(ctx, 0, 4).err(),
            Some(ComputeBufferError::InvalidSize)
        );
        assert_eq!(
            ComputeBuffer::new(ctx, 4, 0).err(),
            Some(ComputeBufferError::InvalidSize)
        );
    });

    let mut bare = ScriptHarness::new();
    let node = bare.spawn();
    bare.ctx(node, |ctx| {
        assert_eq!(
            ComputeBuffer::new(ctx, 1, 4).err(),
            Some(ComputeBufferError::MissingResource("ComputeBufferRegistry"))
        );
    });
}

#[test]
fn set_data_writes_exactly_byte_length_bytes_and_marks_them_for_upload() {
    let (mut harness, node) = harness();
    harness.ctx(node, |ctx| {
        let buffer = ComputeBuffer::new(ctx, 2, 2).unwrap();

        assert_eq!(
            buffer.set_data(ctx, &[1, 2, 3]),
            Err(ComputeBufferError::DataLengthMismatch { expected: 4, found: 3 })
        );
        assert_eq!(buffer.set_data(ctx, &[1, 2, 3, 4]), Ok(()));

        let registry = ctx.resource::<ComputeBufferRegistry>().unwrap();
        let entry = registry.get(buffer.handle()).unwrap();
        assert_eq!(entry.data, vec![1, 2, 3, 4]);
        assert!(entry.dirty);
        drop(registry);

        assert!(
            ctx.resource_mut::<ComputeBufferRegistry>()
                .unwrap()
                .destroy(buffer.handle())
        );
        assert_eq!(
            buffer.set_data(ctx, &[1, 2, 3, 4]),
            Err(ComputeBufferError::InvalidBufferHandle)
        );
    });
}

#[test]
fn dropping_a_buffer_hands_its_handle_to_the_registry_dropped_list() {
    let (mut harness, node) = harness();
    harness.ctx(node, |ctx| {
        let buffer = ComputeBuffer::new(ctx, 1, 4).unwrap();
        let handle = buffer.handle();

        drop(buffer);

        let registry = ctx.resource::<ComputeBufferRegistry>().unwrap();
        assert_eq!(registry.dropped_handles().take(), vec![handle]);
        assert!(registry.get(handle).is_some());
    });
}

// ---- Declared-access scripts -----------------------------------------------

/// Creates a buffer and fills it, declaring `ComputeBuffer` writable, as a
/// game names it through the `script` module.
#[script(access(call_write(ComputeBuffer)))]
#[derive(Clone, Default)]
struct BufferFiller {
    buffer: Option<Arc<ComputeBuffer>>,
}

impl Update for BufferFiller {
    fn update(&mut self, cx: &mut ScriptCtx) {
        let buffer = ComputeBuffer::new(cx, 2, 2).unwrap();
        buffer.set_data(cx, &[1, 2, 3, 4]).unwrap();
        self.buffer = Some(Arc::new(buffer));
    }
}

#[test]
fn a_script_declaring_compute_buffer_writable_creates_and_fills_a_buffer() {
    let (mut harness, node) = harness();
    harness.attach(node, BufferFiller::default());

    harness.update();

    let handle =
        harness.script::<BufferFiller, _>(node, |filler, _| filler.buffer.as_ref().map(|buffer| buffer.handle()));
    let data = harness.ctx(node, |ctx| {
        let registry = ctx.resource::<ComputeBufferRegistry>().unwrap();
        registry.get_data(handle.unwrap()).map(<[u8]>::to_vec)
    });
    assert_eq!(data, Some(vec![1, 2, 3, 4]));
}
