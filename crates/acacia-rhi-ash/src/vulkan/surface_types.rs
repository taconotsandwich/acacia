use std::sync::{Arc, Mutex};

use acacia_rhi::{
    table::Table, ObjectKind, RhiResult, SharedSurfaceTarget, SubmissionId, SurfaceFrameHandle,
    SurfaceHandle, TextureFormat, TextureHandle,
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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SurfaceFrameSynchronization {
    pub image_available: vk::Semaphore,
    pub rendering_finished: vk::Semaphore,
    pub texture: TextureHandle,
    pub required_final_layout: vk::ImageLayout,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FrameSubmissionState {
    Acquired,
    Rendering(SubmissionId),
    Ready(SubmissionId),
}

impl FrameSubmissionState {
    pub fn last_submission(self) -> Option<SubmissionId> {
        match self {
            Self::Acquired => None,
            Self::Rendering(id) | Self::Ready(id) => Some(id),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct NativeSurfaceFrame {
    pub surface: SurfaceHandle,
    pub texture: TextureHandle,
    pub image_index: u32,
    pub swapchain: vk::SwapchainKHR,
    pub synchronization: SurfaceFrameSynchronization,
    pub submission: FrameSubmissionState,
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

    pub(super) fn submitted(&self, token: SurfaceFrameHandle, submission: FrameSubmissionState) {
        lock(&self.values)
            .get_mut(token)
            .expect("the serialized API gate retains every prepared frame")
            .submission = submission;
    }

    pub(super) fn any_for_surface(&self, surface: SurfaceHandle) -> bool {
        lock(&self.values).any(|frame| frame.surface == surface)
    }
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
