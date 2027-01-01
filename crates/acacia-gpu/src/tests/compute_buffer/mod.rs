use super::*;

#[test]
fn create_and_get() {
    let mut reg = ComputeBufferRegistry::new();
    let h = reg.create(4, 4).unwrap();
    let entry = reg.get(h).unwrap();
    assert_eq!(entry.count, 4);
    assert_eq!(entry.stride, 4);
    assert_eq!(entry.data.len(), 16);
}

#[test]
fn create_zero_count_fails() {
    let mut reg = ComputeBufferRegistry::new();
    assert!(reg.create(0, 4).is_none());
}

#[test]
fn create_zero_stride_fails() {
    let mut reg = ComputeBufferRegistry::new();
    assert!(reg.create(4, 0).is_none());
}

#[test]
fn create_refuses_buffers_larger_than_the_byte_limit() {
    let mut registry = ComputeBufferRegistry::new();
    assert!(registry.create(u32::MAX, u32::MAX).is_none());
    assert!(registry.create(MAX_COMPUTE_BUFFER_BYTES as u32 / 4 + 1, 4).is_none());
}

#[test]
fn dropped_handles_share_one_list_per_registry() {
    let mut registry = ComputeBufferRegistry::new();
    let handle = registry.create(1, 4).unwrap();

    registry.dropped_handles().push(handle);

    assert_eq!(registry.dropped_handles().take(), vec![handle]);
    assert!(registry.dropped_handles().take().is_empty());
}

#[test]
fn set_data_roundtrip() {
    let mut reg = ComputeBufferRegistry::new();
    let h = reg.create(4, 4).unwrap();
    let data: Vec<u8> = (0..16).collect();
    assert_eq!(reg.set_data(h, &data), Ok(()));
    assert_eq!(reg.get_data(h).unwrap(), &data[..]);
}

#[test]
fn set_data_wrong_length() {
    let mut reg = ComputeBufferRegistry::new();
    let h = reg.create(4, 4).unwrap();
    let data = vec![0u8; 8]; // too short
    assert_eq!(
        reg.set_data(h, &data),
        Err(ComputeDataError::DataLengthMismatch { expected: 16, found: 8 })
    );
    reg.destroy(h);
    assert_eq!(reg.set_data(h, &data), Err(ComputeDataError::InvalidBufferHandle));
}

#[test]
fn set_data_marks_dirty() {
    let mut reg = ComputeBufferRegistry::new();
    let h = reg.create(2, 4).unwrap();
    assert!(!reg.get(h).unwrap().dirty);
    let data = vec![0u8; 8];
    assert_eq!(reg.set_data(h, &data), Ok(()));
    assert!(reg.get(h).unwrap().dirty);
}

#[test]
fn sync_gpu_to_cpu_without_gpu_buffer_is_noop() {
    let Some(gpu) = crate::test_helpers::try_init_gpu() else {
        return;
    };
    let mut reg = ComputeBufferRegistry::new();
    let store = BufferStore::new();
    let h = reg.create(2, 4).unwrap();

    assert!(!reg.sync_gpu_to_cpu(h, &gpu, &store).unwrap());
}

#[test]
fn sync_gpu_to_cpu_preserves_dirty_cpu_data() {
    let Some(gpu) = crate::test_helpers::try_init_gpu() else {
        return;
    };
    let mut reg = ComputeBufferRegistry::new();
    let mut store = BufferStore::new();
    let h = reg.create(2, 4).unwrap();
    assert!(reg.ensure_gpu_buffer(h, &gpu, &mut store).is_some());

    let data = 7u32
        .to_le_bytes()
        .into_iter()
        .chain(8u32.to_le_bytes())
        .collect::<Vec<_>>();
    assert_eq!(reg.set_data(h, &data), Ok(()));
    assert!(!reg.sync_gpu_to_cpu(h, &gpu, &store).unwrap());

    assert_eq!(reg.get_data(h).unwrap(), &data[..]);
    assert!(reg.get(h).unwrap().dirty);
}

#[test]
fn sync_gpu_to_cpu_handles_unaligned_size() {
    let Some(gpu) = crate::test_helpers::try_init_gpu() else {
        return;
    };
    let mut reg = ComputeBufferRegistry::new();
    let mut store = BufferStore::new();
    let h = reg.create(3, 1).unwrap();
    assert_eq!(reg.set_data(h, &[1, 2, 3]), Ok(()));
    assert!(reg.ensure_gpu_buffer(h, &gpu, &mut store).is_some());

    assert!(reg.sync_gpu_to_cpu(h, &gpu, &store).unwrap());
    assert_eq!(reg.get_data(h).unwrap(), &[1, 2, 3]);
}

#[test]
fn dirty_gpu_upload_handles_unaligned_size() {
    let Some(gpu) = crate::test_helpers::try_init_gpu() else {
        return;
    };
    let mut reg = ComputeBufferRegistry::new();
    let mut store = BufferStore::new();
    let h = reg.create(3, 1).unwrap();
    assert!(reg.ensure_gpu_buffer(h, &gpu, &mut store).is_some());
    assert_eq!(reg.set_data(h, &[4, 5, 6]), Ok(()));

    assert!(reg.ensure_gpu_buffer(h, &gpu, &mut store).is_some());
    assert!(!reg.get(h).unwrap().dirty);
    assert!(reg.sync_gpu_to_cpu(h, &gpu, &store).unwrap());
    assert_eq!(reg.get_data(h).unwrap(), &[4, 5, 6]);
}

/// Poll `request` until it is done or failed, for at most 20 seconds.
fn wait_for(request: &crate::GpuReadbackRequest) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while !request.done() && request.error().is_none() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

#[test]
fn queued_buffer_readback_reads_the_bytes_the_gpu_buffer_holds() {
    use crate::readback::{BufferReadbackQueue, execute_buffer_readbacks};

    let Some(gpu) = crate::test_helpers::try_init_gpu() else {
        return;
    };
    let mut reg = ComputeBufferRegistry::new();
    let mut store = BufferStore::new();
    let mut queue = BufferReadbackQueue::new();
    let h = reg.create(3, 1).unwrap();
    assert_eq!(reg.set_data(h, &[7, 8, 9]), Ok(()));

    let request = queue.enqueue(h);
    execute_buffer_readbacks(&mut queue, &mut reg, None, &gpu, &mut store);
    wait_for(&request);

    assert!(request.done());
    assert_eq!(request.error(), None);
    assert!(!reg.get(h).unwrap().dirty, "the pending data was uploaded first");
    assert!(reg.get(h).unwrap().gpu_buffer.is_some());
    let mut out = vec![0xAB; 5];
    assert_eq!(request.get_data_into(&mut out), Ok(3));
    assert_eq!(out, [7, 8, 9]);
}

#[test]
fn queued_buffer_readback_fails_for_a_destroyed_buffer() {
    use crate::readback::{BufferReadbackQueue, execute_buffer_readbacks};

    let gpu = crate::test_helpers::backend::Fixture::new().gpu;
    let mut reg = ComputeBufferRegistry::new();
    let mut store = BufferStore::new();
    let mut queue = BufferReadbackQueue::new();
    let h = reg.create(1, 4).unwrap();
    assert!(reg.destroy(h));

    let request = queue.enqueue(h);
    execute_buffer_readbacks(&mut queue, &mut reg, None, &gpu, &mut store);
    assert_eq!(request.error(), Some(crate::ReadbackError::SourceDestroyed));
    assert!(!request.done());
}

#[test]
fn destroy_invalidates_handle() {
    let mut reg = ComputeBufferRegistry::new();
    let h = reg.create(4, 4).unwrap();
    assert!(reg.destroy(h));
    assert!(reg.get(h).is_none());
}

#[test]
fn stale_handle_after_reuse() {
    let mut reg = ComputeBufferRegistry::new();
    let h1 = reg.create(2, 4).unwrap();
    reg.destroy(h1);
    let h2 = reg.create(8, 4).unwrap();
    assert!(reg.get(h1).is_none());
    let entry = reg.get(h2).unwrap();
    assert_eq!(entry.count, 8);
}

#[test]
fn double_destroy_returns_false() {
    let mut reg = ComputeBufferRegistry::new();
    let h = reg.create(4, 4).unwrap();
    assert!(reg.destroy(h));
    assert!(!reg.destroy(h));
}

#[test]
fn every_buffer_can_hold_indirect_arguments_and_be_read_back() {
    for usage in [
        BufferUsages::STORAGE,
        BufferUsages::INDIRECT,
        BufferUsages::COPY_SRC,
        BufferUsages::COPY_DST,
    ] {
        assert!(COMPUTE_BUFFER_USAGE.contains(usage), "{usage:?}");
    }
}
