use super::*;
use crate::test_helpers::try_init_gpu;
use crate::{BufferDescriptor, BufferUsages};

#[test]
fn empty_batch_does_not_submit() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut batch = FrameUploadBatch::new();

    assert!(!batch.submit(&gpu).unwrap());
    assert!(batch.is_empty());
}

#[test]
fn queued_writes_submit_together_and_clear_the_batch() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut buffers = BufferStore::new();
    let first = buffers.create(
        &gpu,
        &BufferDescriptor {
            label: "frame upload first",
            size: 64,
            usage: BufferUsages::COPY_DST | BufferUsages::UNIFORM,
        },
    );
    let second = buffers.create(
        &gpu,
        &BufferDescriptor {
            label: "frame upload second",
            size: 64,
            usage: BufferUsages::COPY_DST | BufferUsages::UNIFORM,
        },
    );
    let mut batch = FrameUploadBatch::new();
    batch.write(&buffers, first, 0, &[1; 64]).unwrap();
    batch.write(&buffers, second, 0, &[2; 64]).unwrap();

    assert_eq!(batch.pending_write_count(), 2);
    assert!(batch.submit(&gpu).unwrap());
    assert!(batch.is_empty());
    gpu.poll_wait().unwrap();
}

#[test]
fn queued_write_retains_a_released_store_buffer_until_submission() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut buffers = BufferStore::new();
    let handle = buffers.create(
        &gpu,
        &BufferDescriptor {
            label: "retained frame upload",
            size: 16,
            usage: BufferUsages::COPY_DST,
        },
    );
    let mut batch = FrameUploadBatch::new();
    batch.write(&buffers, handle, 0, &[3; 16]).unwrap();
    buffers.release_handle(handle).unwrap();

    assert!(batch.submit(&gpu).unwrap());
    gpu.poll_wait().unwrap();
}
