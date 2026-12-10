use std::{
    any::Any,
    collections::HashMap,
    sync::{Arc, Mutex},
};

use acacia_rhi::{TextureAccess, TextureHandle};
use ash::vk;

use super::device::lock;

/// External video-decode synchronization queued for the next render submission
/// that reads `texture`.
#[derive(Clone, Debug)]
pub(super) struct VideoFrameSync {
    pub texture: TextureHandle,
    pub wait_semaphore: Option<vk::Semaphore>,
    pub src_queue_family: Option<u32>,
    pub semaphore_owner: Option<Arc<dyn Any + Send + Sync>>,
}

/// Queue of external video frame syncs waiting for an RHI submission to touch
/// their target texture.
#[derive(Default)]
pub(super) struct PendingVideoSyncs {
    entries: Mutex<HashMap<TextureHandle, VideoFrameSync>>,
}

impl PendingVideoSyncs {
    /// Registers the sync record for `texture`, returning any unconsumed
    /// binary semaphore that was previously queued for that texture.
    pub fn queue(&self, sync: VideoFrameSync) -> Option<vk::Semaphore> {
        let mut entries = lock(&self.entries);
        entries
            .insert(sync.texture, sync)
            .and_then(|previous| previous.wait_semaphore)
    }

    pub fn remove(&self, texture: TextureHandle) {
        lock(&self.entries).remove(&texture);
    }

    /// Collects matching sync entries without removing them so failed submission
    /// validation leaves them intact.
    pub fn peek_for_accesses(&self, accesses: &[TextureAccess]) -> Vec<VideoFrameSync> {
        let entries = lock(&self.entries);
        if entries.is_empty() {
            return Vec::new();
        }
        let handles = match_plan_textures(&entries, accesses);
        handles
            .into_iter()
            .filter_map(|handle| entries.get(&handle).cloned())
            .collect()
    }

    pub fn take_committed(&self, committed: &[VideoFrameSync]) {
        if committed.is_empty() {
            return;
        }
        let mut entries = lock(&self.entries);
        for sync in committed {
            // Only remove the entry if it is still the same generation/semaphore
            // we planned against.
            if let Some(current) = entries.get(&sync.texture)
                && current.wait_semaphore == sync.wait_semaphore
                && current.src_queue_family == sync.src_queue_family
            {
                entries.remove(&sync.texture);
            }
        }
    }
}

/// Returns the deduplicated texture handles present in both `entries` and
/// `accesses`, preserving first-seen order.
pub(super) fn match_plan_textures<V>(
    entries: &HashMap<TextureHandle, V>,
    accesses: &[TextureAccess],
) -> Vec<TextureHandle> {
    let mut matched = Vec::new();
    for access in accesses {
        if entries.contains_key(&access.texture) && !matched.contains(&access.texture) {
            matched.push(access.texture);
        }
    }
    matched
}

/// Returns the source queue family when an external write released ownership
/// from a different queue family than `render_queue_family`.
pub(super) fn queue_family_acquire_source(src_queue_family: Option<u32>, render_queue_family: u32) -> Option<u32> {
    src_queue_family.filter(|&family| family != render_queue_family)
}

/// Pipeline stages that read or copy an acquired video-decode frame.
pub(super) fn video_sample_stages() -> vk::PipelineStageFlags {
    vk::PipelineStageFlags::VERTEX_SHADER
        | vk::PipelineStageFlags::FRAGMENT_SHADER
        | vk::PipelineStageFlags::COMPUTE_SHADER
        | vk::PipelineStageFlags::TRANSFER
}

/// Access flags granted when an external video-decode frame becomes ready for
/// sampling or transfer on the render queue.
pub(super) fn video_sample_access() -> vk::AccessFlags {
    vk::AccessFlags::SHADER_READ | vk::AccessFlags::TRANSFER_READ
}

/// Builds the queue-family ownership acquire barrier transitioning a ring
/// frame from `TRANSFER_DST_OPTIMAL` into `SHADER_READ_ONLY_OPTIMAL`.
pub(super) fn video_acquire_barrier(
    image: vk::Image,
    src_queue_family: u32,
    dst_queue_family: u32,
) -> vk::ImageMemoryBarrier<'static> {
    vk::ImageMemoryBarrier::default()
        .src_access_mask(vk::AccessFlags::empty())
        .dst_access_mask(video_sample_access())
        .old_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
        .new_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
        .src_queue_family_index(src_queue_family)
        .dst_queue_family_index(dst_queue_family)
        .image(image)
        .subresource_range(vk::ImageSubresourceRange {
            aspect_mask: vk::ImageAspectFlags::COLOR,
            base_mip_level: 0,
            level_count: 1,
            base_array_layer: 0,
            layer_count: 1,
        })
}

#[cfg(test)]
#[path = "../tests/vulkan/video_sync/mod.rs"]
mod tests;
