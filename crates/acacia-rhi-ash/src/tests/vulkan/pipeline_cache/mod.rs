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
