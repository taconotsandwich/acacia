use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};

use acacia_rhi::{
    ObjectKind, RhiResult, SharedSurfaceTarget, SubmissionId, SurfaceFrameHandle, SurfaceHandle, TextureFormat,
    TextureHandle, table::Table,
};
use ash::vk;

use super::device::{DeviceOwner, lock};

/// Maximum frames kept in flight per surface before `present` waits on the
/// oldest submitted frame.
pub(super) const MAX_FRAMES_IN_FLIGHT: usize = 2;

pub(super) struct NativeSurface {
    pub value: vk::SurfaceKHR,
    pub label: Option<String>,
    pub _target: SharedSurfaceTarget,
    pub configuration: Option<ConfiguredSurface>,
    pub in_flight_presents: VecDeque<SubmissionId>,
    pub retired_swapchains: Vec<(SubmissionId, ConfiguredSurface)>,
    pub owner: Arc<DeviceOwner>,
}

pub(super) struct ConfiguredSurface {
    pub value: vk::SwapchainKHR,
    pub extent: vk::Extent2D,
    pub format: TextureFormat,
    pub image_handles: Vec<TextureHandle>,
    pub acquire_semaphores: Vec<AcquireSemaphore>,
    pub next_acquire: usize,
    pub present_semaphores: Vec<vk::Semaphore>,
    pub last_submission: Option<SubmissionId>,
    pub needs_reconfigure: bool,
    pub owner: Arc<DeviceOwner>,
}

#[derive(Clone, Copy)]
pub(super) struct AcquireSemaphore {
    pub semaphore: vk::Semaphore,
    pub last_submission: Option<SubmissionId>,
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
    pub acquire_slot: usize,
    pub swapchain: vk::SwapchainKHR,
    pub synchronization: SurfaceFrameSynchronization,
    pub submission: FrameSubmissionState,
}

pub(super) fn record_configured_submission(configured: &mut ConfiguredSurface, acquire_slot: usize, id: SubmissionId) {
    configured.last_submission = Some(configured.last_submission.map_or(id, |previous| previous.max(id)));
    if let Some(slot) = configured.acquire_semaphores.get_mut(acquire_slot) {
        slot.last_submission = Some(slot.last_submission.map_or(id, |previous| previous.max(id)));
    }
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
        for acquire in &self.acquire_semaphores {
            // SAFETY: every semaphore handle was created by this logical device, device idle is
            // established before whole-device teardown, and retired swapchains drop only after a
            // later queue submission has completed.
            unsafe { self.owner.raw().destroy_semaphore(acquire.semaphore, None) };
        }
        for &semaphore in &self.present_semaphores {
            // SAFETY: same lifetime guarantee as acquire_semaphores above.
            unsafe { self.owner.raw().destroy_semaphore(semaphore, None) };
        }
        let loader = ash::khr::swapchain::Device::new(self.owner.instance().raw(), self.owner.raw());
        // SAFETY: this wrapper owns the swapchain and is dropped either after device idle or once
        // a later queue submission after its final presentation has completed.
        unsafe { loader.destroy_swapchain(self.value, None) };
    }
}

impl Drop for NativeSurface {
    fn drop(&mut self) {
        self.retired_swapchains.clear();
        drop(self.configuration.take());
        let loader = ash::khr::surface::Instance::new(self.owner.instance().entry(), self.owner.instance().raw());
        // SAFETY: the retained target and instance outlive this owned surface, and every swapchain
        // created from it has been destroyed before the surface itself.
        unsafe { loader.destroy_surface(self.value, None) };
    }
}
