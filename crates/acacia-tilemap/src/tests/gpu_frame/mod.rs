use super::*;

#[test]
fn buffer_capacity_is_power_of_two_with_a_small_allocation_floor() {
    assert_eq!(next_buffer_capacity(0), 64);
    assert_eq!(next_buffer_capacity(1), 64);
    assert_eq!(next_buffer_capacity(64), 64);
    assert_eq!(next_buffer_capacity(65), 128);
    assert_eq!(next_buffer_capacity(257), 512);
}

#[test]
fn upload_buffer_reuses_capacity_and_skips_unchanged_payloads() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let usage = acacia_gpu::api::BufferUsages::STORAGE | acacia_gpu::api::BufferUsages::COPY_DST;
    let mut buffer = GpuUploadBuffer::new(usage);

    buffer.write(&gpu, "tilemap-test", &[1; 16], true).unwrap();
    assert_eq!(buffer.capacity, 64);
    assert_eq!(buffer.buffer_revision, 1);
    assert_eq!(buffer.write_revision, 1);

    buffer.write(&gpu, "tilemap-test", &[1; 16], false).unwrap();
    assert_eq!(buffer.buffer_revision, 1);
    assert_eq!(buffer.write_revision, 1);

    buffer.write(&gpu, "tilemap-test", &[2; 16], true).unwrap();
    assert_eq!(buffer.buffer_revision, 1);
    assert_eq!(buffer.write_revision, 2);

    buffer.write(&gpu, "tilemap-test", &[3; 68], true).unwrap();
    assert_eq!(buffer.capacity, 128);
    assert_eq!(buffer.buffer_revision, 2);
    assert_eq!(buffer.write_revision, 3);
}

#[test]
fn shared_view_layout_clone_preserves_pipeline_identity() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let sprite_layout = acacia_render2d::view_bind_group_layout(&gpu).unwrap();
    let shared_layout = sprite_layout.clone();
    let duplicate_layout = acacia_render2d::view_bind_group_layout(&gpu).unwrap();

    assert_eq!(sprite_layout, shared_layout);
    assert_ne!(sprite_layout, duplicate_layout);
}
