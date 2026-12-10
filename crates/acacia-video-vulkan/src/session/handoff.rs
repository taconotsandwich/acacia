//! GPU image handoff onto the renderer's queue when the decode family cannot
//! transfer.
//!
//! The decode queue releases each picture to the renderer's queue family,
//! which acquires it, copies its planes into the destination NV12 ring image,
//! and releases the decode picture back. A last decode-queue batch acquires it
//! again, so every picture belongs to the decode family before the next decode
//! references it, as on the one-queue path.

use ash::vk;

use super::Session;
use super::commands::{CopySource, QueueHandoff};
use super::error::{SessionError, vk_error};

pub(super) struct Handoff {
    pub(super) families: QueueHandoff,
    /// On the transfer family; owns `copy`.
    command_pool: vk::CommandPool,
    pub(super) copy: vk::CommandBuffer,
    /// On the decode family, from the session's own pool.
    pub(super) give_back: vk::CommandBuffer,
    /// Signaled by the decode batch and waited on by the copy.
    pub(super) released: vk::Semaphore,
    /// Signaled by the copy and waited on by the decode queue's acquire.
    pub(super) returned: vk::Semaphore,
}

impl Handoff {
    /// Creates the transfer family's command buffer, a second decode family
    /// command buffer from `decode_pool`, and both semaphores.
    pub(super) fn create(
        device: &ash::Device,
        decode_pool: vk::CommandPool,
        families: QueueHandoff,
    ) -> Result<Self, SessionError> {
        let mut handoff = Self {
            families,
            command_pool: vk::CommandPool::null(),
            copy: vk::CommandBuffer::null(),
            give_back: vk::CommandBuffer::null(),
            released: vk::Semaphore::null(),
            returned: vk::Semaphore::null(),
        };
        if let Err(error) = handoff.create_objects(device, decode_pool) {
            handoff.destroy(device);
            return Err(error);
        }
        Ok(handoff)
    }

    fn create_objects(&mut self, device: &ash::Device, decode_pool: vk::CommandPool) -> Result<(), SessionError> {
        let pool_info = vk::CommandPoolCreateInfo::default().queue_family_index(self.families.transfer_family);
        // SAFETY: the probe chose this family from the renderer's queue, so
        // the device created a queue in it; the pool is owned here.
        self.command_pool = unsafe { device.create_command_pool(&pool_info, None) }
            .map_err(|result| vk_error("vkCreateCommandPool(readback)", result))?;
        self.copy = allocate_command_buffer(device, self.command_pool)?;
        self.give_back = allocate_command_buffer(device, decode_pool)?;
        self.released = create_semaphore(device)?;
        self.returned = create_semaphore(device)?;
        Ok(())
    }

    /// Readies the copy command buffer for recording. The session's own pool
    /// reset readies `give_back`.
    pub(super) fn reset(&self, device: &ash::Device) -> Result<(), SessionError> {
        // SAFETY: the session's fence, on the batch after the copy, signaled
        // before this reset, so the copy command buffer is not pending.
        unsafe { device.reset_command_pool(self.command_pool, vk::CommandPoolResetFlags::empty()) }
            .map_err(|result| vk_error("vkResetCommandPool(readback)", result))
    }

    /// Destroys what this handoff owns; `give_back` goes with the session's
    /// pool.
    pub(super) fn destroy(&mut self, device: &ash::Device) {
        // SAFETY: no submission that uses these objects is pending; each
        // non-null handle was created on this device and is destroyed once.
        unsafe {
            for semaphore in [&mut self.released, &mut self.returned] {
                if *semaphore != vk::Semaphore::null() {
                    device.destroy_semaphore(*semaphore, None);
                    *semaphore = vk::Semaphore::null();
                }
            }
            if self.command_pool != vk::CommandPool::null() {
                device.destroy_command_pool(self.command_pool, None);
                self.command_pool = vk::CommandPool::null();
                self.copy = vk::CommandBuffer::null();
            }
        }
    }
}

impl Session {
    /// Records the copy and optional acquire-back for a picture released from
    /// the decode queue.
    pub(super) fn record_handoff(&self, source: CopySource) -> Result<(), SessionError> {
        let Some(handoff) = &self.handoff else {
            return Ok(());
        };
        let Some(copy) = source.copy else {
            return Ok(());
        };
        self.recorder_for(handoff.copy).record_handoff_copy(
            source.resource,
            source.video_layout,
            copy,
            handoff.families,
        )?;
        self.recorder_for(handoff.give_back).record_handoff_return(
            source.resource,
            source.video_layout,
            handoff.families,
        )
    }

    /// Records a direct render-queue copy from an image already owned by the
    /// render queue family into the NV12 ring destination.
    pub(super) fn record_render_direct_copy(&self, source: CopySource) -> Result<(), SessionError> {
        let handoff = self
            .handoff
            .as_ref()
            .ok_or_else(|| SessionError::Unsupported("direct render copy requires a handoff".to_owned()))?;
        let copy = source
            .copy
            .ok_or_else(|| SessionError::Unsupported("direct render copy requires a destination".to_owned()))?;
        self.recorder_for(handoff.copy)
            .record_direct_copy(source.resource, copy, handoff.families.transfer_family)
    }
}

fn allocate_command_buffer(device: &ash::Device, pool: vk::CommandPool) -> Result<vk::CommandBuffer, SessionError> {
    let allocate_info = vk::CommandBufferAllocateInfo::default()
        .command_pool(pool)
        .level(vk::CommandBufferLevel::PRIMARY)
        .command_buffer_count(1);
    // SAFETY: the pool is live and owned by this session.
    let buffers = unsafe { device.allocate_command_buffers(&allocate_info) }
        .map_err(|result| vk_error("vkAllocateCommandBuffers(readback)", result))?;
    buffers
        .first()
        .copied()
        .ok_or_else(|| SessionError::Unsupported("Vulkan returned no readback command buffer".to_owned()))
}

fn create_semaphore(device: &ash::Device) -> Result<vk::Semaphore, SessionError> {
    // SAFETY: the create info contains no pointers and the semaphore is owned
    // by the handoff.
    unsafe { device.create_semaphore(&vk::SemaphoreCreateInfo::default(), None) }
        .map_err(|result| vk_error("vkCreateSemaphore", result))
}
