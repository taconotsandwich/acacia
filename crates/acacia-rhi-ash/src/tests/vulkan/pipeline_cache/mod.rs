use super::*;
use crate::vulkan::live_device::live_adapter;
use acacia_rhi::GraphicsFeatures;

#[test]
fn checkpoint_marks_cache_dirty() {
    let Some(device) = live_adapter().and_then(|live| live.open(GraphicsFeatures::empty())) else {
        return;
    };
    let mut cache = PipelineCache {
        handle: vk::PipelineCache::null(),
        disk: None,
        dirty: 0,
        last_save: Instant::now(),
    };
    cache.checkpoint(device.owner.raw());
    assert_eq!(cache.dirty, 1);
}

struct TempDirGuard(std::path::PathBuf);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn save_persists_dirty_cache_to_disk_and_clears_dirty_flag() {
    let Some(device) = live_adapter().and_then(|live| live.open(GraphicsFeatures::empty())) else {
        return;
    };
    let dir = TempDirGuard(std::env::temp_dir().join(format!("acacia-rhi-ash-cache-save-{}", std::process::id())));
    let _ = std::fs::remove_dir_all(&dir.0);
    std::fs::create_dir_all(&dir.0).expect("create temporary pipeline cache directory");
    let create_info = vk::PipelineCacheCreateInfo::default();
    // SAFETY: device is a live logical Vulkan device and create_info uses default empty state.
    let handle = unsafe { device.owner.raw().create_pipeline_cache(&create_info, None) }
        .expect("create temporary Vulkan pipeline cache");
    let mut cache = PipelineCache {
        handle,
        disk: Some(DiskPipelineCache::at(&dir.0, b"test-app", "ash-vulkan", b"test-device")),
        dirty: 1,
        last_save: Instant::now(),
    };
    cache.save(device.owner.raw());
    assert_eq!(cache.dirty, 0);
    assert!(
        cache
            .disk
            .as_ref()
            .expect("disk cache present")
            .load()
            .expect("load persisted pipeline cache")
            .is_some(),
        "save persists pipeline cache bytes to disk",
    );
    cache.destroy(device.owner.raw());
}
