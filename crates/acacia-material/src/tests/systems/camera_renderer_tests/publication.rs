use crate::{CameraUniformBuffer, CameraUniforms};
use acacia_gpu::{BindGroupStore, BufferHandle, BufferStore, FrameUploadBatch, GpuDevice};
use bytemuck::Zeroable;

pub(super) fn prove(gpu: &GpuDevice) {
    let mut buffers = BufferStore::new();
    let mut groups = BindGroupStore::new();
    let mut camera = CameraUniformBuffer::new(gpu, &mut buffers, &mut groups);
    let mut first = CameraUniforms::zeroed();
    first.near = 1.0;
    let mut second = first;
    second.near = 2.0;
    let mut uploads = FrameUploadBatch::new();
    assert!(camera.published_uniforms().is_none());
    assert!(camera.queue_upload(&mut uploads, &buffers, &first));
    assert!(
        camera.published_uniforms().is_none(),
        "queued is not submitted"
    );
    assert!(!camera.queue_upload(&mut uploads, &buffers, &first));
    assert_eq!(
        uploads.pending_write_count(),
        1,
        "queued bytes still deduplicate"
    );
    uploads.clear();
    assert!(!camera.submit_uploads(gpu, &buffers, &mut uploads).unwrap());
    assert!(
        camera.published_uniforms().is_none(),
        "canceled bytes cannot publish"
    );
    assert!(camera.queue_upload(&mut uploads, &buffers, &first));
    assert!(camera.submit_uploads(gpu, &buffers, &mut uploads).unwrap());
    assert_eq!(
        bytemuck::bytes_of(&camera.published_uniforms().unwrap()),
        bytemuck::bytes_of(&first)
    );
    assert!(!camera.queue_upload(&mut uploads, &buffers, &first));
    assert!(!camera.submit_uploads(gpu, &buffers, &mut uploads).unwrap());
    assert!(
        camera.published_uniforms().is_some(),
        "unchanged submitted bytes remain valid"
    );
    assert!(camera.queue_upload(&mut uploads, &buffers, &second));
    uploads
        .write(&buffers, camera.buffer, 0, bytemuck::bytes_of(&first))
        .unwrap();
    assert!(camera.submit_uploads(gpu, &buffers, &mut uploads).unwrap());
    assert!(
        camera.published_uniforms().is_none(),
        "later overlapping write invalidates the queued identity"
    );
    assert!(camera.queue_upload(&mut uploads, &buffers, &second));
    assert!(camera.submit_uploads(gpu, &buffers, &mut uploads).unwrap());
    assert_eq!(camera.published_uniforms().unwrap().near, second.near);
    let mut third = second;
    third.frame_index = 1;
    assert!(camera.queue_upload(&mut uploads, &buffers, &third));
    uploads
        .write(
            &buffers,
            camera.buffer,
            std::mem::offset_of!(CameraUniforms, near) as u64,
            bytemuck::bytes_of(&first.near),
        )
        .unwrap();
    assert!(camera.submit_uploads(gpu, &buffers, &mut uploads).unwrap());
    assert!(
        camera.published_uniforms().is_none(),
        "partial later writes cannot publish the old full snapshot"
    );
    assert!(camera.queue_upload(&mut uploads, &buffers, &third));
    assert!(camera.submit_uploads(gpu, &buffers, &mut uploads).unwrap());
    let original = camera.buffer;
    camera.buffer = BufferHandle::PLACEHOLDER;
    assert!(
        camera.published_uniforms().is_none(),
        "snapshot is bound to its actual buffer handle"
    );
    assert!(camera.submit_uploads(gpu, &buffers, &mut uploads).is_err());
    assert!(camera.write_uniforms(gpu, &buffers, &second).is_err());
    assert!(camera.published_uniforms().is_none());
    camera.buffer = original;
    assert!(camera.write_uniforms(gpu, &buffers, &second).unwrap());
    assert_eq!(camera.published_uniforms().unwrap().near, second.near);
    assert!(!camera.write_uniforms(gpu, &buffers, &second).unwrap());
    gpu.poll_wait().unwrap();
}
