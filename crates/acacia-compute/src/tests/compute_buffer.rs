use acacia_gpu::{ComputeBufferRegistry, ComputeBufferType};
use acacia_script_host::test_harness::ScriptHarness;

use super::*;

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
        let buffer = ComputeBuffer::new(ctx, 3, 4, ComputeBufferType::IndirectArguments).unwrap();

        assert_eq!(buffer.count(), 3);
        assert_eq!(buffer.stride(), 4);
        assert_eq!(buffer.byte_length(), 12);
        assert_eq!(buffer.buffer_type(), ComputeBufferType::IndirectArguments);
        let registry = ctx.resource::<ComputeBufferRegistry>().unwrap();
        let entry = registry.get(buffer.handle()).unwrap();
        assert_eq!((entry.count, entry.stride), (3, 4));
        assert_eq!(entry.buffer_type, ComputeBufferType::IndirectArguments);
        assert_eq!(entry.data, vec![0; 12]);
    });
}

#[test]
fn new_refuses_empty_buffers_and_worlds_without_compute() {
    let (mut harness, node) = harness();
    harness.ctx(node, |ctx| {
        assert_eq!(
            ComputeBuffer::new(ctx, 0, 4, ComputeBufferType::Default).err(),
            Some(ComputeBufferError::InvalidSize)
        );
        assert_eq!(
            ComputeBuffer::new(ctx, 4, 0, ComputeBufferType::Default).err(),
            Some(ComputeBufferError::InvalidSize)
        );
    });

    let mut bare = ScriptHarness::new();
    let node = bare.spawn();
    bare.ctx(node, |ctx| {
        assert_eq!(
            ComputeBuffer::new(ctx, 1, 4, ComputeBufferType::Default).err(),
            Some(ComputeBufferError::MissingResource("ComputeBufferRegistry"))
        );
    });
}

#[test]
fn set_data_writes_exactly_byte_length_bytes_and_marks_them_for_upload() {
    let (mut harness, node) = harness();
    harness.ctx(node, |ctx| {
        let buffer = ComputeBuffer::new(ctx, 2, 2, ComputeBufferType::Raw).unwrap();

        assert_eq!(buffer.set_data(ctx, &[1, 2, 3]), Err(ComputeBufferError::DataRejected));
        assert_eq!(buffer.set_data(ctx, &[1, 2, 3, 4]), Ok(()));

        let registry = ctx.resource::<ComputeBufferRegistry>().unwrap();
        let entry = registry.get(buffer.handle()).unwrap();
        assert_eq!(entry.data, vec![1, 2, 3, 4]);
        assert!(entry.dirty);
    });
}

#[test]
fn dropping_a_buffer_hands_its_handle_to_the_registry_dropped_list() {
    let (mut harness, node) = harness();
    harness.ctx(node, |ctx| {
        let buffer = ComputeBuffer::new(ctx, 1, 4, ComputeBufferType::Default).unwrap();
        let handle = buffer.handle();

        drop(buffer);

        let registry = ctx.resource::<ComputeBufferRegistry>().unwrap();
        assert_eq!(registry.dropped_handles().take(), vec![handle]);
        assert!(registry.get(handle).is_some());
    });
}
