use super::*;

#[test]
fn buffer_size_for_zero_uses_minimum_one_element() {
    assert_eq!(buffer_size_for(0), INSTANCE_DATA_SIZE);
}

#[test]
fn buffer_size_for_default_capacity() {
    assert_eq!(
        buffer_size_for(DEFAULT_INSTANCE_CAPACITY),
        DEFAULT_INSTANCE_CAPACITY as u64 * INSTANCE_DATA_SIZE,
    );
}

#[test]
fn instance_data_size_constant_matches_struct() {
    assert_eq!(
        std::mem::size_of::<InstanceData>() as u64,
        INSTANCE_DATA_SIZE
    );
}

#[test]
fn unchanged_instances_do_not_queue_another_upload() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut buffers = BufferStore::new();
    let mut bind_groups = BindGroupStore::new();
    let mut gpu_buffer = InstanceGpuBuffer::with_capacity(&gpu, &mut buffers, &mut bind_groups, 1);
    let mut cpu_buffer = InstanceBuffer::with_capacity(1);
    cpu_buffer.push(bytemuck::Zeroable::zeroed());
    let mut uploads = FrameUploadBatch::new();

    assert!(gpu_buffer
        .upload(
            &gpu,
            &mut buffers,
            &mut uploads,
            &mut bind_groups,
            &cpu_buffer,
        )
        .unwrap());
    assert_eq!(uploads.pending_write_count(), 1);
    uploads.submit(&gpu).unwrap();

    assert!(!gpu_buffer
        .upload(
            &gpu,
            &mut buffers,
            &mut uploads,
            &mut bind_groups,
            &cpu_buffer,
        )
        .unwrap());
    assert_eq!(uploads.pending_write_count(), 0);
}
