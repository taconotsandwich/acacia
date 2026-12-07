use super::*;

#[test]
fn checkpoint_marks_dirty_only_when_not_forced() {
    let (_, _, device, _) = crate::headless_tests::noop_adapter_and_device();
    // SAFETY: creating a fallback pipeline cache without prior serialized data is valid for the live device.
    let cache = unsafe {
        device.create_pipeline_cache(&wgpu::PipelineCacheDescriptor {
            label: Some("checkpoint test cache"),
            data: None,
            fallback: true,
        })
    };
    let Some(disk) = DiskPipelineCache::for_device("wgpu-test", b"checkpoint-flag-test") else {
        return;
    };
    let mut persistence = Persistence {
        disk,
        dirty: 0,
        last_save: Instant::now(),
    };
    persistence.checkpoint(&cache, false);
    assert_eq!(persistence.dirty, 1);
}
