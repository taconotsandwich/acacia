mod commands;
mod create;
mod dpb;
mod error;
mod handoff;
mod limits;
mod profile;
mod resources;
mod ring;
mod submit;

use std::any::Any;
use std::ptr;
use std::sync::Arc;
use std::time::Duration;

use acacia_gpu::{ExchangeFrame, GpuDevice};
use acacia_rhi_ash::VulkanInterop;
use acacia_video::decode::InterruptFlag;
use ash::vk;
use ash::vk::native::{
    StdVideoAV1Level, StdVideoAV1SequenceHeader, StdVideoDecodeAV1PictureInfo, StdVideoDecodeAV1ReferenceInfo,
};

use self::commands::{
    CommandRecorder, CopyDestination, CopySource, DecodeRecord, PictureResourceRecord, ReferenceRecord,
};
pub(crate) use self::error::SessionError;
use self::handoff::Handoff;
use self::limits::VideoSessionRequest;
pub(crate) use self::limits::{ACTIVE_REFERENCE_PICTURE_COUNT, DPB_SLOT_COUNT};
use self::resources::{BufferResource, ImageResource};
use self::ring::{Nv12Ring, SlotSemaphore, needs_ring_qf_release, ring_copy_extent};
use self::submit::SubmitMode;
use crate::av1::ReferenceSlots;
use crate::barrier::PipelineBarrier2;
use crate::probe::{OutputMode, ProbeSupport};

const REFERENCE_NAME_COUNT: usize = 8;
const FENCE_POLL: Duration = Duration::from_millis(5);
const FENCE_DEADLINE: Duration = Duration::from_secs(30);

#[derive(Clone, Copy)]
struct StoredReference {
    info: StdVideoDecodeAV1ReferenceInfo,
    extent: vk::Extent2D,
}

/// Parsed AV1 state and packet ranges needed by one Vulkan decode operation.
pub(crate) struct DecodeSubmission<'a> {
    /// Complete packet bytes copied to the aligned video bitstream buffer.
    pub(crate) packet: &'a [u8],
    /// Vulkan standard-header picture metadata with stable pointed-to data.
    pub(crate) picture_info: &'a StdVideoDecodeAV1PictureInfo,
    /// Standard-header state retained if this picture enters the DPB.
    pub(crate) reference_info: StdVideoDecodeAV1ReferenceInfo,
    /// Byte offset of the uncompressed frame header in `packet`.
    pub(crate) frame_header_offset: u32,
    /// Byte offsets of tile data, relative to the beginning of `packet`.
    pub(crate) tile_offsets: &'a [u32],
    /// Byte sizes corresponding one-for-one with `tile_offsets`.
    pub(crate) tile_sizes: &'a [u32],
    /// AV1 reference-name indices for LAST_FRAME through ALTREF_FRAME.
    pub(crate) reference_frame_indices: [u8; vk::MAX_VIDEO_AV1_REFERENCES_PER_FRAME_KHR],
    /// Coded size of this picture, which may be smaller than the sequence maximum.
    pub(crate) coded_extent: vk::Extent2D,
    /// Whether this decoded picture is immediately displayed.
    pub(crate) show: bool,
    /// Whether a later show_existing_frame may display this picture.
    pub(crate) showable: bool,
}

/// One AV1 Vulkan Video session and every Vulkan object it directly owns.
pub(crate) struct Session {
    interop: VulkanInterop,
    video_queue: ash::khr::video_queue::Device,
    video_decode: ash::khr::video_decode_queue::Device,
    pipeline_barrier2: PipelineBarrier2,
    support: ProbeSupport,
    request: VideoSessionRequest,
    // Multi-planar 4:2:0 images require even allocation dimensions, while AV1
    // coded dimensions may be odd. Video-session bounds remain `max_extent`.
    image_extent: vk::Extent2D,
    video_session: vk::VideoSessionKHR,
    session_memory: Vec<vk::DeviceMemory>,
    parameters: vk::VideoSessionParametersKHR,
    // Nine resources for separate images, or one nine-layer resource.
    dpb: Vec<ImageResource>,
    output: Option<ImageResource>,
    bitstream: Option<BufferResource>,
    ring: Nv12Ring,
    command_pool: vk::CommandPool,
    command_buffer: vk::CommandBuffer,
    // Present when the decode family cannot transfer.
    handoff: Option<Handoff>,
    fence: vk::Fence,
    reference_slots: ReferenceSlots<usize>,
    slot_states: [Option<StoredReference>; DPB_SLOT_COUNT],
    // Retained backup images for showable pictures when `OutputMode::Distinct`
    // would otherwise overwrite `output` on the next decode.
    showable_backups: [Option<ImageResource>; DPB_SLOT_COUNT],
    showable_slots: [bool; DPB_SLOT_COUNT],
    layouts_initialized: bool,
    needs_reset: bool,
    in_flight: bool,
}

impl Session {
    /// Creates and binds an AV1 video session on the renderer's logical device.
    pub(crate) fn new(
        gpu: &GpuDevice,
        interop: VulkanInterop,
        support: ProbeSupport,
        sequence_header: &StdVideoAV1SequenceHeader,
        max_extent: vk::Extent2D,
        max_level: StdVideoAV1Level,
    ) -> Result<Self, SessionError> {
        let request = VideoSessionRequest::new(max_extent, max_level);
        request.validate(support.capabilities)?;
        let image_extent = backing_image_extent(max_extent)?;
        let video_queue = ash::khr::video_queue::Device::new(interop.instance(), interop.device());
        let video_decode = ash::khr::video_decode_queue::Device::new(interop.instance(), interop.device());
        let pipeline_barrier2 = PipelineBarrier2::load(&interop);
        let ring = Nv12Ring::create(gpu, &interop, image_extent)?;
        let mut session = Self {
            interop,
            video_queue,
            video_decode,
            pipeline_barrier2,
            support,
            request,
            image_extent,
            video_session: vk::VideoSessionKHR::null(),
            session_memory: Vec::new(),
            parameters: vk::VideoSessionParametersKHR::null(),
            dpb: Vec::new(),
            output: None,
            bitstream: None,
            ring,
            command_pool: vk::CommandPool::null(),
            command_buffer: vk::CommandBuffer::null(),
            handoff: None,
            fence: vk::Fence::null(),
            reference_slots: ReferenceSlots::default(),
            slot_states: [None; DPB_SLOT_COUNT],
            showable_backups: std::array::from_fn(|_| None),
            showable_slots: [false; DPB_SLOT_COUNT],
            layouts_initialized: false,
            needs_reset: true,
            in_flight: false,
        };
        session.create_video_session()?;
        session.bind_video_session_memory()?;
        session.create_parameters(sequence_header)?;
        session.create_images()?;
        session.ensure_bitstream_capacity(4096)?;
        session.create_command_objects()?;
        Ok(session)
    }

    /// Decodes one parsed AV1 picture and publishes it to the GPU NV12 ring
    /// when `submission.show` is true.
    pub(crate) fn decode(
        &mut self,
        submission: DecodeSubmission<'_>,
        interrupt: &Arc<InterruptFlag>,
    ) -> Result<Option<ExchangeFrame>, SessionError> {
        self.ensure_idle()?;
        if interrupt.is_set() {
            return Err(SessionError::Interrupted);
        }
        self.validate_submission(&submission)?;
        let padded_range = align_up_u64(
            submission.packet.len() as u64,
            self.support.capabilities.min_bitstream_size_alignment,
        )?;
        self.ensure_bitstream_capacity(padded_range)?;
        let bitstream = self
            .bitstream
            .as_ref()
            .ok_or_else(|| SessionError::Unsupported("bitstream buffer was not created".to_owned()))?;
        bitstream.write(self.interop.device(), submission.packet, padded_range as usize)?;

        let (reference_name_slots, references) = self.resolve_references(&submission)?;
        let setup_slot = self.free_dpb_slot()?;
        let setup = ReferenceRecord {
            slot_index: setup_slot,
            resource: self.dpb_picture_resource(setup_slot)?,
            info: submission.reference_info,
            extent: submission.coded_extent,
        };
        let (output, output_layout) = match self.support.output_mode {
            OutputMode::Distinct => {
                let output = self
                    .output
                    .as_ref()
                    .ok_or_else(|| SessionError::Unsupported("distinct output image is missing".to_owned()))?;
                let view = output.view(0).ok_or_else(|| {
                    SessionError::Unsupported("distinct output image has no layer-zero view".to_owned())
                })?;
                (
                    PictureResourceRecord {
                        image: output.image,
                        view,
                        picture_base_array_layer: 0,
                        image_array_layer: 0,
                    },
                    vk::ImageLayout::VIDEO_DECODE_DST_KHR,
                )
            }
            OutputMode::Coincide => (setup.resource, vk::ImageLayout::VIDEO_DECODE_DPB_KHR),
        };
        let initialize_dpb = if self.layouts_initialized {
            Vec::new()
        } else {
            self.dpb_initialization_resources()?
        };
        let initialize_output = if self.layouts_initialized {
            None
        } else {
            self.output.as_ref().map(|resource| resource.image)
        };
        let refresh_frame_flags = submission.picture_info.refresh_frame_flags;
        let retain_showable = should_retain_showable(submission.showable, refresh_frame_flags);
        let showable_copy = should_copy_showable_backup(self.support.output_mode, retain_showable)
            .then(|| self.ensure_showable_backup(setup_slot))
            .transpose()?;
        let ring_slot = submission
            .show
            .then(|| self.ring.acquire_spare(interrupt))
            .transpose()?;
        let target = ring_slot.as_ref().map(|slot| {
            let info = self.ring.slot(slot.index());
            (info.texture_handle, info.vk_image, Arc::clone(&info.semaphore))
        });
        let render_family = self.interop.render_queue_family_index();
        let release_qf = needs_ring_qf_release(self.support.queue_family_index, render_family, self.handoff.is_some());
        let bitstream_buffer = self
            .bitstream
            .as_ref()
            .ok_or_else(|| SessionError::Unsupported("bitstream buffer is missing".to_owned()))?
            .buffer;
        let copy = if target.is_some() || showable_copy.is_some() {
            Some(CopyDestination {
                ring_image: target.as_ref().map(|(_, image, _)| *image),
                extent: ring_copy_extent(submission.coded_extent, self.ring.extent),
                release_to_family: destination_release_family(target.is_some(), release_qf, render_family),
                showable_copy,
            })
        } else {
            None
        };
        let output_source = CopySource {
            resource: output,
            video_layout: output_layout,
            copy,
        };
        self.prepare_command_buffer()?;
        self.recorder().record_decode(&DecodeRecord {
            bitstream_buffer,
            bitstream_range: padded_range,
            picture_info: submission.picture_info,
            frame_header_offset: submission.frame_header_offset,
            tile_offsets: submission.tile_offsets,
            tile_sizes: submission.tile_sizes,
            reference_name_slots,
            references: &references,
            setup,
            output: output_source,
            coded_extent: submission.coded_extent,
            initialize_dpb_images: &initialize_dpb,
            initialize_output_image: initialize_output,
            reset_session: self.needs_reset,
        })?;
        self.submit_ring_work(target, release_qf, false, output_source, interrupt)?;
        self.layouts_initialized = true;
        self.needs_reset = false;
        if refresh_frame_flags == 0 {
            // Vulkan still needs a setup resource for this decode, but AV1's
            // reference frame update process (section 7.20) retains a picture
            // only for bits set in refresh_frame_flags.
            self.slot_states[setup_slot] = None;
        } else {
            self.slot_states[setup_slot] = Some(StoredReference {
                info: submission.reference_info,
                extent: submission.coded_extent,
            });
            self.reference_slots.refresh(refresh_frame_flags, setup_slot);
        }
        self.showable_slots[setup_slot] = retain_showable;
        self.release_unshowable_pictures();
        Ok(ring_slot.map(|slot| self.ring.publish(slot)))
    }

    /// Republishes the AV1 reference picture a `show_existing_frame` displays
    /// onto a spare GPU NV12 ring slot.
    pub(crate) fn show_existing(
        &mut self,
        reference_name: u8,
        refresh_frame_flags: u8,
        interrupt: &Arc<InterruptFlag>,
    ) -> Result<(ExchangeFrame, vk::Extent2D), SessionError> {
        self.ensure_idle()?;
        if interrupt.is_set() {
            return Err(SessionError::Interrupted);
        }
        let slot = self.populated_slot(reference_name as usize)?;
        let stored_extent = self.slot_states[slot]
            .ok_or(SessionError::UnfilledDpbSlot {
                reference_name: reference_name as usize,
                slot,
            })?
            .extent;
        if !self.showable_slots[slot] {
            return Err(SessionError::ReferenceSlot(format!(
                "AV1 reference name {reference_name} names DPB slot {slot}, whose picture is not showable"
            )));
        }
        // A shown key frame refreshes every name and cannot be shown again.
        if should_clear_showable_on_refresh(refresh_frame_flags) {
            self.showable_slots[slot] = false;
        }
        let ring_slot = self.ring.acquire_spare(interrupt)?;
        let info = self.ring.slot(ring_slot.index());
        let target = (info.texture_handle, info.vk_image, Arc::clone(&info.semaphore));
        let render_family = self.interop.render_queue_family_index();
        let release_qf = needs_ring_qf_release(self.support.queue_family_index, render_family, self.handoff.is_some());
        let (resource, video_layout, direct_render) = match self.support.output_mode {
            OutputMode::Coincide => (
                self.dpb_picture_resource(slot)?,
                vk::ImageLayout::VIDEO_DECODE_DPB_KHR,
                false,
            ),
            OutputMode::Distinct => {
                let backup = self.showable_backups[slot].as_ref().ok_or_else(|| {
                    SessionError::ReferenceSlot(format!(
                        "AV1 reference name {reference_name} names DPB slot {slot} with no retained backup"
                    ))
                })?;
                (
                    PictureResourceRecord {
                        image: backup.image,
                        view: vk::ImageView::null(),
                        picture_base_array_layer: 0,
                        image_array_layer: 0,
                    },
                    vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                    self.handoff.is_some(),
                )
            }
        };
        let source = CopySource {
            resource,
            video_layout,
            copy: Some(CopyDestination {
                ring_image: Some(target.1),
                extent: ring_copy_extent(stored_extent, self.ring.extent),
                release_to_family: release_qf.then_some(render_family),
                showable_copy: None,
            }),
        };
        self.prepare_command_buffer()?;
        if !direct_render {
            self.recorder().record_existing_picture(source)?;
        }
        self.submit_ring_work(Some(target), release_qf, direct_render, source, interrupt)?;
        // AV1 section 5.9.2 refreshes every logical reference when the shown
        // existing picture is a key frame. No new physical picture is decoded;
        // all refreshed names therefore alias the slot selected above.
        self.reference_slots.refresh(refresh_frame_flags, slot);
        self.release_unshowable_pictures();
        Ok((self.ring.publish(ring_slot), stored_extent))
    }

    /// Drops the kept picture of every slot no AV1 reference name holds any
    /// more, since no show_existing_frame can reach it.
    fn release_unshowable_pictures(&mut self) {
        release_unshowable_slots(&mut self.showable_slots, &self.reference_slots);
    }

    /// Clears AV1 reference-name mappings; the next decode resets codec state.
    pub(crate) fn reset(&mut self) -> Result<(), SessionError> {
        self.ensure_idle()?;
        reset_slot_tracking(
            &mut self.reference_slots,
            &mut self.slot_states,
            &mut self.showable_slots,
            &mut self.needs_reset,
        );
        Ok(())
    }

    fn prepare_command_buffer(&self) -> Result<(), SessionError> {
        // SAFETY: `ensure_idle` established the previous submission is done;
        // the fence and command pool belong to this device.
        unsafe {
            self.interop
                .device()
                .reset_fences(&[self.fence])
                .map_err(|result| error::vk_error("vkResetFences", result))?;
            self.interop
                .device()
                .reset_command_pool(self.command_pool, vk::CommandPoolResetFlags::empty())
                .map_err(|result| error::vk_error("vkResetCommandPool", result))?;
        }
        match &self.handoff {
            Some(handoff) => handoff.reset(self.interop.device()),
            None => Ok(()),
        }
    }

    fn recorder(&self) -> CommandRecorder<'_> {
        self.recorder_for(self.command_buffer)
    }

    fn recorder_for(&self, command_buffer: vk::CommandBuffer) -> CommandRecorder<'_> {
        CommandRecorder {
            device: self.interop.device(),
            pipeline_barrier2: self.pipeline_barrier2,
            video_queue: &self.video_queue,
            video_decode: &self.video_decode,
            command_buffer,
            video_session: self.video_session,
            parameters: self.parameters,
            decode_family: self.support.queue_family_index,
            handoff: self.handoff.as_ref().map(|handoff| handoff.families),
        }
    }

    fn ensure_idle(&self) -> Result<(), SessionError> {
        if self.in_flight {
            Err(SessionError::Unsupported(
                "a previous Vulkan decode submission is still in flight".to_owned(),
            ))
        } else {
            Ok(())
        }
    }

    fn ensure_bitstream_capacity(&mut self, size: vk::DeviceSize) -> Result<(), SessionError> {
        if self.bitstream.as_ref().is_some_and(|buffer| buffer.capacity >= size) {
            return Ok(());
        }
        let mut av1_profile = profile::av1_profile();
        let video_profile = profile::video_profile(&mut av1_profile);
        let video_profiles = [video_profile];
        let replacement = BufferResource::create(
            self.interop.instance(),
            self.interop.device(),
            self.interop.physical_device(),
            size.max(1),
            vk::BufferUsageFlags::VIDEO_DECODE_SRC_KHR,
            Some(&video_profiles),
        )?;
        if let Some(mut old) = self.bitstream.replace(replacement) {
            old.destroy(self.interop.device());
        }
        Ok(())
    }

    fn ensure_showable_backup(&mut self, slot: usize) -> Result<vk::Image, SessionError> {
        if let Some(backup) = &self.showable_backups[slot] {
            return Ok(backup.image);
        }
        let format = self.support.picture_format.format;
        let create_info = vk::ImageCreateInfo::default()
            .flags(vk::ImageCreateFlags::empty())
            .image_type(vk::ImageType::TYPE_2D)
            .format(format)
            .extent(vk::Extent3D {
                width: self.image_extent.width,
                height: self.image_extent.height,
                depth: 1,
            })
            .mip_levels(1)
            .array_layers(1)
            .samples(vk::SampleCountFlags::TYPE_1)
            .tiling(vk::ImageTiling::OPTIMAL)
            .usage(showable_backup_usage())
            .sharing_mode(vk::SharingMode::EXCLUSIVE)
            .initial_layout(vk::ImageLayout::UNDEFINED);
        let backup = ImageResource::create(
            self.interop.instance(),
            self.interop.device(),
            self.interop.physical_device(),
            &create_info,
            |_| Vec::new(),
        )?;
        let image = backup.image;
        self.showable_backups[slot] = Some(backup);
        Ok(image)
    }

    fn submit_ring_work(
        &mut self,
        target: Option<(acacia_rhi::TextureHandle, vk::Image, Arc<SlotSemaphore>)>,
        release_qf: bool,
        direct_render: bool,
        source: CopySource,
        interrupt: &Arc<InterruptFlag>,
    ) -> Result<(), SessionError> {
        if let Some((texture, _, semaphore)) = target {
            if release_qf {
                let owner: Arc<dyn Any + Send + Sync> = semaphore.clone();
                let displaced = self.interop.queue_video_frame_sync(
                    texture,
                    Some(semaphore.handle),
                    Some(self.support.queue_family_index),
                    Some(owner),
                );
                return self.submit_and_wait(
                    SubmitMode::VideoOnly {
                        wait_semaphore: displaced,
                        signal_semaphore: Some(semaphore.handle),
                    },
                    interrupt,
                );
            }
            self.interop.queue_video_frame_sync(texture, None, None, None);
        }
        match plan_ring_submit(direct_render, self.handoff.is_some(), source.copy.is_some()) {
            RingSubmitPlan::RenderDirect => {
                self.record_render_direct_copy(source)?;
                self.submit_and_wait(SubmitMode::RenderDirect, interrupt)
            }
            RingSubmitPlan::Handoff => {
                self.record_handoff(source)?;
                self.submit_and_wait(SubmitMode::Handoff, interrupt)
            }
            RingSubmitPlan::VideoOnly => self.submit_and_wait(
                SubmitMode::VideoOnly {
                    wait_semaphore: None,
                    signal_semaphore: None,
                },
                interrupt,
            ),
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if self.in_flight && self.fence != vk::Fence::null() {
            // SAFETY: querying this owned fence does not wait or mutate it.
            let finished = unsafe { self.interop.device().get_fence_status(self.fence) }.unwrap_or(false);
            if !finished {
                // A timed-out queue may still access every object below. Vulkan
                // provides no cancellation primitive, so sound teardown must
                // quarantine them instead of destroying live GPU resources. A
                // deliberately leaked interop clone retains the device owner;
                // otherwise Rust would drop the Session's own Arc after Drop.
                std::mem::forget(self.interop.clone());
                return;
            }
        }
        let device = self.interop.device();
        if let Some(handoff) = &mut self.handoff {
            handoff.destroy(device);
        }
        // SAFETY: no queue submission is in flight; every non-null handle below
        // is directly owned by this Session and destroyed once, child first.
        unsafe {
            if self.fence != vk::Fence::null() {
                device.destroy_fence(self.fence, None);
                self.fence = vk::Fence::null();
            }
            if self.command_pool != vk::CommandPool::null() {
                device.destroy_command_pool(self.command_pool, None);
                self.command_pool = vk::CommandPool::null();
                self.command_buffer = vk::CommandBuffer::null();
            }
        }
        for backup in self.showable_backups.iter_mut().flatten() {
            backup.destroy(device);
        }
        if let Some(buffer) = &mut self.bitstream {
            buffer.destroy(device);
        }
        if let Some(output) = &mut self.output {
            output.destroy(device);
        }
        for image in &mut self.dpb {
            image.destroy(device);
        }
        // SAFETY: parameters are a child of the session; all command buffers
        // and image resources which referenced them are already destroyed.
        unsafe {
            if self.parameters != vk::VideoSessionParametersKHR::null() {
                (self.video_queue.fp().destroy_video_session_parameters_khr)(
                    device.handle(),
                    self.parameters,
                    ptr::null(),
                );
                self.parameters = vk::VideoSessionParametersKHR::null();
            }
            if self.video_session != vk::VideoSessionKHR::null() {
                (self.video_queue.fp().destroy_video_session_khr)(device.handle(), self.video_session, ptr::null());
                self.video_session = vk::VideoSessionKHR::null();
            }
            for memory in self.session_memory.drain(..) {
                device.free_memory(memory, None);
            }
        }
    }
}

/// Returns the even allocation extent required by Vulkan's 4:2:0 image formats.
///
/// This padding applies only to image storage. Video session and picture
/// resources continue to use the exact AV1 coded dimensions.
pub(crate) fn backing_image_extent(coded_extent: vk::Extent2D) -> Result<vk::Extent2D, SessionError> {
    Ok(vk::Extent2D {
        width: round_up_to_even(coded_extent.width, "width")?,
        height: round_up_to_even(coded_extent.height, "height")?,
    })
}

fn round_up_to_even(value: u32, axis: &'static str) -> Result<u32, SessionError> {
    value.checked_add(value & 1).ok_or_else(|| {
        SessionError::InvalidSubmission(format!(
            "AV1 {axis} cannot be padded to the even extent required by a 4:2:0 Vulkan image"
        ))
    })
}

fn validate_picture_extent(extent: vk::Extent2D, min: vk::Extent2D, max: vk::Extent2D) -> Result<(), SessionError> {
    if extent.width < min.width || extent.height < min.height || extent.width > max.width || extent.height > max.height
    {
        Err(SessionError::InvalidSubmission(format!(
            "picture extent {}x{} is outside device/session range {}x{}..={}x{}",
            extent.width, extent.height, min.width, min.height, max.width, max.height
        )))
    } else {
        Ok(())
    }
}

fn align_up_u64(value: u64, alignment: u64) -> Result<u64, SessionError> {
    let alignment = alignment.max(1);
    let remainder = value % alignment;
    if remainder == 0 {
        Ok(value)
    } else {
        value
            .checked_add(alignment - remainder)
            .ok_or_else(|| SessionError::InvalidSubmission("aligned bitstream size overflows u64".to_owned()))
    }
}

pub(super) fn should_retain_showable(showable: bool, refresh_frame_flags: u8) -> bool {
    showable && refresh_frame_flags != 0
}

pub(super) fn should_copy_showable_backup(output_mode: OutputMode, retain_showable: bool) -> bool {
    output_mode == OutputMode::Distinct && retain_showable
}

pub(super) fn destination_release_family(has_target: bool, release_qf: bool, render_family: u32) -> Option<u32> {
    (has_target && release_qf).then_some(render_family)
}

pub(super) fn should_clear_showable_on_refresh(refresh_frame_flags: u8) -> bool {
    refresh_frame_flags != 0
}

pub(super) fn release_unshowable_slots(
    showable_slots: &mut [bool; DPB_SLOT_COUNT],
    reference_slots: &ReferenceSlots<usize>,
) {
    let named = (0_u8..REFERENCE_NAME_COUNT as u8)
        .filter_map(|name| reference_slots.get(name).copied())
        .collect::<Vec<_>>();
    for (slot, showable) in showable_slots.iter_mut().enumerate() {
        if !named.contains(&slot) {
            *showable = false;
        }
    }
}

pub(super) fn reset_slot_tracking<T: Copy>(
    reference_slots: &mut ReferenceSlots<usize>,
    slot_states: &mut [Option<T>; DPB_SLOT_COUNT],
    showable_slots: &mut [bool; DPB_SLOT_COUNT],
    needs_reset: &mut bool,
) {
    reference_slots.clear();
    *slot_states = [None; DPB_SLOT_COUNT];
    *showable_slots = [false; DPB_SLOT_COUNT];
    *needs_reset = true;
}

pub(super) fn showable_backup_usage() -> vk::ImageUsageFlags {
    vk::ImageUsageFlags::TRANSFER_DST | vk::ImageUsageFlags::TRANSFER_SRC
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RingSubmitPlan {
    RenderDirect,
    Handoff,
    VideoOnly,
}

pub(super) fn plan_ring_submit(direct_render: bool, has_handoff: bool, has_copy: bool) -> RingSubmitPlan {
    if direct_render {
        RingSubmitPlan::RenderDirect
    } else if has_handoff && has_copy {
        RingSubmitPlan::Handoff
    } else {
        RingSubmitPlan::VideoOnly
    }
}

#[cfg(test)]
#[path = "../tests/session/extent.rs"]
mod extent_tests;
