use std::sync::Arc;
use std::time::{Duration, Instant};

use acacia_gpu::{ExchangeFrame, ExchangeSlot, GpuDevice, TextureConsumer, TextureProducer, texture_exchange_over};
use acacia_rhi::{Extent3d, TextureDescriptor, TextureDimension, TextureFormat, TextureHandle, TextureUsages};
use acacia_rhi_ash::VulkanInterop;
use acacia_video::decode::InterruptFlag;
use ash::vk;

use super::error::{SessionError, vk_error};
use super::{FENCE_DEADLINE, Session};

pub(super) const RING_SLOT_COUNT: usize = 3;
const RING_POLL_INTERVAL: Duration = Duration::from_millis(1);

/// A binary semaphore owned by a ring slot and safely retained across queue
/// submissions if the video session drops before the render queue consumes it.
pub(super) struct SlotSemaphore {
    interop: VulkanInterop,
    pub(super) handle: vk::Semaphore,
}

impl SlotSemaphore {
    fn create(interop: VulkanInterop) -> Result<Arc<Self>, SessionError> {
        let create_info = vk::SemaphoreCreateInfo::default();
        // SAFETY: create_info is valid and the retained interop keeps the
        // logical device alive until Drop destroys this semaphore.
        let handle = unsafe { interop.device().create_semaphore(&create_info, None) }
            .map_err(|result| vk_error("vkCreateSemaphore(ring)", result))?;
        Ok(Arc::new(Self { interop, handle }))
    }
}

impl Drop for SlotSemaphore {
    fn drop(&mut self) {
        if self.handle != vk::Semaphore::null() {
            // SAFETY: the semaphore is no longer referenced by any live queue
            // submission; interop guarantees the logical device is still valid.
            unsafe { self.interop.device().destroy_semaphore(self.handle, None) };
            self.handle = vk::Semaphore::null();
        }
    }
}

pub(super) struct RingSlotInfo {
    pub(super) texture_handle: TextureHandle,
    pub(super) vk_image: vk::Image,
    pub(super) semaphore: Arc<SlotSemaphore>,
}

/// Three-image `Nv12` exchange keeping decoded frames resident on the GPU.
pub(super) struct Nv12Ring {
    producer: TextureProducer,
    consumer: TextureConsumer,
    slots: Vec<RingSlotInfo>,
    next_cursor: usize,
    pub(super) extent: vk::Extent2D,
}

impl Nv12Ring {
    pub(super) fn create(gpu: &GpuDevice, interop: &VulkanInterop, extent: vk::Extent2D) -> Result<Self, SessionError> {
        let usage = TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST | TextureUsages::COPY_SRC;
        let mut textures = Vec::with_capacity(RING_SLOT_COUNT);
        let mut slots = Vec::with_capacity(RING_SLOT_COUNT);
        for index in 0..RING_SLOT_COUNT {
            let texture = gpu
                .create_texture(
                    &TextureDescriptor::new(
                        Extent3d {
                            width: extent.width,
                            height: extent.height,
                            depth_or_array_layers: 1,
                        },
                        TextureDimension::D2,
                        TextureFormat::Nv12,
                        usage,
                    )
                    .with_label(format!("vulkan_video_nv12_{index}")),
                )
                .map_err(|error| SessionError::Unsupported(format!("create Nv12 ring texture {index}: {error}")))?;
            let texture_handle = texture.raw();
            let vk_image = interop.texture_image(texture_handle).ok_or_else(|| {
                SessionError::Unsupported("renderer did not expose a Vulkan image for Nv12 ring texture".to_owned())
            })?;
            let semaphore = SlotSemaphore::create(interop.clone())?;
            slots.push(RingSlotInfo {
                texture_handle,
                vk_image,
                semaphore,
            });
            textures.push(texture);
        }
        let (producer, consumer) = texture_exchange_over(gpu, textures);
        Ok(Self {
            producer,
            consumer,
            slots,
            next_cursor: 0,
            extent,
        })
    }

    pub(super) fn acquire_spare(&mut self, interrupt: &Arc<InterruptFlag>) -> Result<ExchangeSlot, SessionError> {
        let started = Instant::now();
        loop {
            if interrupt.is_set() {
                return Err(SessionError::Interrupted);
            }
            let spare = [self.slot_is_spare(0)?, self.slot_is_spare(1)?, self.slot_is_spare(2)?];
            if let Some(index) = choose_ring_slot(self.next_cursor, spare)
                && let Some(slot) = self
                    .producer
                    .acquire_slot(index)
                    .map_err(|error| SessionError::Unsupported(format!("acquire Nv12 ring slot {index}: {error}")))?
            {
                self.next_cursor = advance_ring_cursor(index);
                return Ok(slot);
            }
            if ring_wait_timed_out(started.elapsed(), FENCE_DEADLINE) {
                return Err(SessionError::FenceTimeout {
                    milliseconds: FENCE_DEADLINE.as_millis() as u64,
                });
            }
            std::thread::sleep(RING_POLL_INTERVAL);
        }
    }

    fn slot_is_spare(&self, index: usize) -> Result<bool, SessionError> {
        self.producer
            .is_spare(index)
            .map_err(|error| SessionError::Unsupported(format!("check Nv12 ring slot {index}: {error}")))
    }

    pub(super) fn publish(&mut self, slot: ExchangeSlot) -> ExchangeFrame {
        self.producer.publish(slot)
    }

    pub(super) fn consumer(&self) -> TextureConsumer {
        self.consumer.clone()
    }

    pub(super) fn slot(&self, index: usize) -> &RingSlotInfo {
        &self.slots[index]
    }
}

impl Session {
    pub(crate) fn consumer(&self) -> TextureConsumer {
        self.ring.consumer()
    }
}

pub(super) fn ring_wait_timed_out(elapsed: Duration, deadline: Duration) -> bool {
    elapsed >= deadline
}

/// Returns the first spare slot index at or after `cursor`, wrapping around the
/// ring, or `None` when every slot is busy.
pub(super) fn choose_ring_slot(cursor: usize, spare: [bool; RING_SLOT_COUNT]) -> Option<usize> {
    let start = cursor % RING_SLOT_COUNT;
    (0..RING_SLOT_COUNT)
        .map(|offset| (start + offset) % RING_SLOT_COUNT)
        .find(|&slot| spare[slot])
}

/// Advances the ring search cursor past `chosen`.
pub(super) fn advance_ring_cursor(chosen: usize) -> usize {
    (chosen + 1) % RING_SLOT_COUNT
}

/// Whether the decode-queue copy must release ownership of the ring image to
/// the render queue family before the render queue samples it.
pub(super) fn needs_ring_qf_release(decode_family: u32, render_family: u32, has_handoff: bool) -> bool {
    !has_handoff && decode_family != render_family
}

/// Clamps `coded` to `backing` so copies stay within both the decoded picture
/// and the even-padded ring storage extent.
pub(super) fn ring_copy_extent(coded: vk::Extent2D, backing: vk::Extent2D) -> vk::Extent2D {
    vk::Extent2D {
        width: coded.width.min(backing.width),
        height: coded.height.min(backing.height),
    }
}

/// Returns `PLANE_0` (luma) and `PLANE_1` (subsampled interleaved chroma)
/// `vkCmdCopyImage` regions for a 2-plane 4:2:0 copy of `extent`.
pub(super) fn nv12_copy_regions(extent: vk::Extent2D, src_base_layer: u32, dst_base_layer: u32) -> [vk::ImageCopy; 2] {
    let luma_extent = vk::Extent3D {
        width: extent.width,
        height: extent.height,
        depth: 1,
    };
    let chroma_extent = vk::Extent3D {
        width: extent.width.div_ceil(2),
        height: extent.height.div_ceil(2),
        depth: 1,
    };
    let subresource = |aspect, base_array_layer| {
        vk::ImageSubresourceLayers::default()
            .aspect_mask(aspect)
            .mip_level(0)
            .base_array_layer(base_array_layer)
            .layer_count(1)
    };
    [
        vk::ImageCopy::default()
            .src_subresource(subresource(vk::ImageAspectFlags::PLANE_0, src_base_layer))
            .dst_subresource(subresource(vk::ImageAspectFlags::PLANE_0, dst_base_layer))
            .extent(luma_extent),
        vk::ImageCopy::default()
            .src_subresource(subresource(vk::ImageAspectFlags::PLANE_1, src_base_layer))
            .dst_subresource(subresource(vk::ImageAspectFlags::PLANE_1, dst_base_layer))
            .extent(chroma_extent),
    ]
}

#[cfg(test)]
#[path = "../tests/session/ring.rs"]
mod tests;
