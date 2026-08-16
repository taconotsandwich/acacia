use std::sync::{Arc, Mutex};

use acacia_rhi::{
    table::Table, ObjectKind, RhiResult, SharedSurfaceTarget, SurfaceFrameHandle, SurfaceHandle,
    TextureFormat, TextureHandle,
};
use ash::vk;

use super::device::{lock, DeviceOwner};

pub(super) struct NativeSurface {
    pub value: vk::SurfaceKHR,
    pub label: Option<String>,
    pub _target: SharedSurfaceTarget,
    pub configuration: Option<ConfiguredSurface>,
    pub owner: Arc<DeviceOwner>,
}

pub(super) struct ConfiguredSurface {
    pub value: vk::SwapchainKHR,
    pub extent: vk::Extent2D,
    pub format: TextureFormat,
    pub image_handles: Vec<TextureHandle>,
    pub synchronizations: Vec<FrameSynchronization>,
    pub next_synchronization: usize,
    pub needs_reconfigure: bool,
    pub owner: Arc<DeviceOwner>,
}

#[derive(Clone, Copy)]
pub(super) struct FrameSynchronization {
    pub image_available: vk::Semaphore,
    pub rendering_finished: vk::Semaphore,
    pub completion_fence: vk::Fence,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SurfaceFrameSynchronization {
    pub image_available: vk::Semaphore,
    pub rendering_finished: vk::Semaphore,
    pub completion_fence: vk::Fence,
    pub texture: TextureHandle,
    pub required_final_layout: vk::ImageLayout,
}

#[derive(Clone, Copy)]
pub(super) struct NativeSurfaceFrame {
    pub surface: SurfaceHandle,
    pub texture: TextureHandle,
    pub image_index: u32,
    pub swapchain: vk::SwapchainKHR,
    pub synchronization: SurfaceFrameSynchronization,
}

pub(crate) struct SurfaceFrameTable {
    values: Mutex<Table<NativeSurfaceFrame>>,
}

impl SurfaceFrameTable {
    pub(super) const fn new() -> Self {
        Self {
            values: Mutex::new(Table::new(ObjectKind::Surface, 12)),
        }
    }

    pub(super) fn insert(&self, frame: NativeSurfaceFrame) -> SurfaceFrameHandle {
        lock(&self.values).insert(frame)
    }

    pub(super) fn get(&self, token: SurfaceFrameHandle) -> RhiResult<NativeSurfaceFrame> {
        lock(&self.values).get(token).copied()
    }

    pub(super) fn remove(&self, token: SurfaceFrameHandle) -> RhiResult<NativeSurfaceFrame> {
        lock(&self.values).remove(token)
    }

    pub(super) fn any_for_surface(&self, surface: SurfaceHandle) -> bool {
        lock(&self.values).any(|frame| frame.surface == surface)
    }
}

// Returns the synchronization a submission containing this frame must consume. No submission
// path consumes it yet, so presentation is incomplete until submission waits on
// `image_available`, signals `rendering_finished`, and resets then signals `completion_fence`.
#[allow(dead_code)]
pub(crate) fn surface_frame_synchronization(
    frames: &SurfaceFrameTable,
    token: SurfaceFrameHandle,
) -> RhiResult<SurfaceFrameSynchronization> {
    Ok(frames.get(token)?.synchronization)
}

impl Drop for ConfiguredSurface {
    fn drop(&mut self) {
        for synchronization in &self.synchronizations {
            // SAFETY: every synchronization handle was created by this logical device, device
            // idle is established before whole-device teardown, and replacement has no live frame.
            unsafe {
                self.owner
                    .raw()
                    .destroy_semaphore(synchronization.image_available, None);
                self.owner
                    .raw()
                    .destroy_semaphore(synchronization.rendering_finished, None);
                self.owner
                    .raw()
                    .destroy_fence(synchronization.completion_fence, None);
            }
        }
        let loader =
            ash::khr::swapchain::Device::new(self.owner.instance().raw(), self.owner.raw());
        // SAFETY: this wrapper owns the swapchain and all device work is idle before whole-device
        // teardown; reconfiguration drops it only after the replacement was created.
        unsafe { loader.destroy_swapchain(self.value, None) };
    }
}

impl Drop for NativeSurface {
    fn drop(&mut self) {
        drop(self.configuration.take());
        let loader = ash::khr::surface::Instance::new(
            self.owner.instance().entry(),
            self.owner.instance().raw(),
        );
        // SAFETY: the retained target and instance outlive this owned surface, and its swapchain
        // has just been destroyed before the surface itself.
        unsafe { loader.destroy_surface(self.value, None) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn submit_seam_accessor_returns_the_frame_synchronization() {
        let frames = SurfaceFrameTable::new();
        let surface = SurfaceHandle::from_parts(0, 1).expect("generation is nonzero");
        let texture = TextureHandle::from_parts(0, 1).expect("generation is nonzero");
        let expected = SurfaceFrameSynchronization {
            image_available: vk::Semaphore::null(),
            rendering_finished: vk::Semaphore::null(),
            completion_fence: vk::Fence::null(),
            texture,
            required_final_layout: vk::ImageLayout::PRESENT_SRC_KHR,
        };
        let token = frames.insert(NativeSurfaceFrame {
            surface,
            texture,
            image_index: 0,
            swapchain: vk::SwapchainKHR::null(),
            synchronization: expected,
        });

        assert_eq!(
            surface_frame_synchronization(&frames, token).unwrap(),
            expected
        );
    }
}
