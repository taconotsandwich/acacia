mod commands;
mod create;
mod dpb;
mod error;
mod profile;
mod readback;
mod resources;

use std::ptr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use acacia_gpu::VulkanInterop;
use acacia_video::decode::InterruptFlag;
use ash::vk;
use ash::vk::native::{
    StdVideoAV1SequenceHeader, StdVideoDecodeAV1PictureInfo, StdVideoDecodeAV1ReferenceInfo,
};

use self::commands::{CommandRecorder, DecodeRecord, PictureResourceRecord, ReferenceRecord};
pub(crate) use self::error::SessionError;
pub(crate) use self::readback::DecodedPlanes;
use self::readback::PlaneCopyLayout;
use self::resources::{BufferResource, ImageResource};
use crate::av1::ReferenceSlots;
use crate::probe::{OutputMode, ProbeSupport};

const DPB_SLOT_COUNT: usize = 9;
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
}

/// One AV1 Vulkan Video session and every Vulkan object it directly owns.
pub(crate) struct Session {
    interop: VulkanInterop,
    video_queue: ash::khr::video_queue::Device,
    video_decode: ash::khr::video_decode_queue::Device,
    support: ProbeSupport,
    max_extent: vk::Extent2D,
    // Multi-planar 4:2:0 images require even allocation dimensions, while AV1
    // coded dimensions may be odd. Video-session bounds remain `max_extent`.
    image_extent: vk::Extent2D,
    copy_offset_alignment: vk::DeviceSize,
    video_session: vk::VideoSessionKHR,
    session_memory: Vec<vk::DeviceMemory>,
    parameters: vk::VideoSessionParametersKHR,
    // Nine resources for separate images, or one nine-layer resource.
    dpb: Vec<ImageResource>,
    output: Option<ImageResource>,
    bitstream: Option<BufferResource>,
    readback: Option<BufferResource>,
    command_pool: vk::CommandPool,
    command_buffer: vk::CommandBuffer,
    fence: vk::Fence,
    reference_slots: ReferenceSlots<usize>,
    slot_states: [Option<StoredReference>; DPB_SLOT_COUNT],
    layouts_initialized: bool,
    needs_reset: bool,
    in_flight: bool,
}

impl Session {
    /// Creates and binds an AV1 video session on the renderer's logical device.
    pub(crate) fn new(
        interop: VulkanInterop,
        support: ProbeSupport,
        sequence_header: &StdVideoAV1SequenceHeader,
        max_extent: vk::Extent2D,
    ) -> Result<Self, SessionError> {
        validate_extent(max_extent, &support)?;
        let image_extent = backing_image_extent(max_extent)?;
        let video_queue = ash::khr::video_queue::Device::new(interop.instance(), interop.device());
        let video_decode =
            ash::khr::video_decode_queue::Device::new(interop.instance(), interop.device());
        // SAFETY: the physical device belongs to this live instance.
        let properties = unsafe {
            interop
                .instance()
                .get_physical_device_properties(interop.physical_device())
        };
        let mut session = Self {
            interop,
            video_queue,
            video_decode,
            support,
            max_extent,
            image_extent,
            copy_offset_alignment: properties.limits.optimal_buffer_copy_offset_alignment,
            video_session: vk::VideoSessionKHR::null(),
            session_memory: Vec::new(),
            parameters: vk::VideoSessionParametersKHR::null(),
            dpb: Vec::new(),
            output: None,
            bitstream: None,
            readback: None,
            command_pool: vk::CommandPool::null(),
            command_buffer: vk::CommandBuffer::null(),
            fence: vk::Fence::null(),
            reference_slots: ReferenceSlots::default(),
            slot_states: [None; DPB_SLOT_COUNT],
            layouts_initialized: false,
            needs_reset: true,
            in_flight: false,
        };
        session.create_video_session()?;
        session.bind_video_session_memory()?;
        session.create_parameters(sequence_header)?;
        session.create_images()?;
        session.ensure_bitstream_capacity(4096)?;
        let largest_readback = PlaneCopyLayout::new(
            session.support.picture_format.format,
            image_extent,
            max_extent,
            session.copy_offset_alignment,
        )?;
        session.ensure_readback_capacity(largest_readback.byte_len as u64)?;
        session.create_command_objects()?;
        Ok(session)
    }

    /// Decodes one parsed AV1 picture and returns owned planar 4:2:0 samples.
    pub(crate) fn decode(
        &mut self,
        submission: DecodeSubmission<'_>,
        interrupt: &Arc<InterruptFlag>,
    ) -> Result<DecodedPlanes, SessionError> {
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
        let bitstream = self.bitstream.as_ref().ok_or_else(|| {
            SessionError::Unsupported("bitstream buffer was not created".to_owned())
        })?;
        bitstream.write(
            self.interop.device(),
            submission.packet,
            padded_range as usize,
        )?;

        let layout = PlaneCopyLayout::new(
            self.support.picture_format.format,
            self.image_extent,
            submission.coded_extent,
            self.copy_offset_alignment,
        )?;
        self.ensure_readback_capacity(layout.byte_len as u64)?;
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
                let output = self.output.as_ref().ok_or_else(|| {
                    SessionError::Unsupported("distinct output image is missing".to_owned())
                })?;
                let view = output.view(0).ok_or_else(|| {
                    SessionError::Unsupported(
                        "distinct output image has no layer-zero view".to_owned(),
                    )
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
        let readback_buffer = self
            .readback
            .as_ref()
            .ok_or_else(|| SessionError::Unsupported("readback buffer is missing".to_owned()))?
            .buffer;
        let bitstream_buffer = self
            .bitstream
            .as_ref()
            .ok_or_else(|| SessionError::Unsupported("bitstream buffer is missing".to_owned()))?
            .buffer;
        self.prepare_command_buffer()?;
        let recorder = self.recorder();
        recorder.record_decode(&DecodeRecord {
            bitstream_buffer,
            bitstream_range: padded_range,
            picture_info: submission.picture_info,
            frame_header_offset: submission.frame_header_offset,
            tile_offsets: submission.tile_offsets,
            tile_sizes: submission.tile_sizes,
            reference_name_slots,
            references: &references,
            setup,
            output,
            output_layout,
            coded_extent: submission.coded_extent,
            readback_buffer,
            readback_layout: &layout,
            initialize_dpb_images: &initialize_dpb,
            initialize_output_image: initialize_output,
            reset_session: self.needs_reset,
        })?;
        self.submit_and_wait(interrupt)?;
        self.layouts_initialized = true;
        self.needs_reset = false;
        let refresh_frame_flags = submission.picture_info.refresh_frame_flags;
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
            self.reference_slots
                .refresh(refresh_frame_flags, setup_slot);
        }
        self.read_planes(&layout)
    }

    /// Reads a previously decoded AV1 reference selected by show_existing_frame.
    pub(crate) fn read_existing(
        &mut self,
        reference_name: u8,
        refresh_frame_flags: u8,
        interrupt: &Arc<InterruptFlag>,
    ) -> Result<(DecodedPlanes, vk::Extent2D), SessionError> {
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
        let layout = PlaneCopyLayout::new(
            self.support.reference_format.format,
            self.image_extent,
            stored_extent,
            self.copy_offset_alignment,
        )?;
        self.ensure_readback_capacity(layout.byte_len as u64)?;
        let readback_buffer = self
            .readback
            .as_ref()
            .ok_or_else(|| SessionError::Unsupported("readback buffer is missing".to_owned()))?
            .buffer;
        self.prepare_command_buffer()?;
        self.recorder().record_existing(
            self.dpb_picture_resource(slot)?,
            readback_buffer,
            &layout,
        )?;
        self.submit_and_wait(interrupt)?;
        let planes = self.read_planes(&layout)?;
        // AV1 section 5.9.2 refreshes every logical reference when the shown
        // existing picture is a key frame. No new physical picture is decoded;
        // all refreshed names therefore alias the slot selected above.
        self.reference_slots.refresh(refresh_frame_flags, slot);
        Ok((planes, stored_extent))
    }

    /// Clears AV1 reference-name mappings; the next decode resets codec state.
    pub(crate) fn reset(&mut self) -> Result<(), SessionError> {
        self.ensure_idle()?;
        self.reference_slots.clear();
        self.slot_states = [None; DPB_SLOT_COUNT];
        self.needs_reset = true;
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
                .map_err(|result| error::vk_error("vkResetCommandPool", result))
        }
    }

    fn recorder(&self) -> CommandRecorder<'_> {
        CommandRecorder {
            device: self.interop.device(),
            video_queue: &self.video_queue,
            video_decode: &self.video_decode,
            command_buffer: self.command_buffer,
            video_session: self.video_session,
            parameters: self.parameters,
        }
    }

    fn submit_and_wait(&mut self, interrupt: &Arc<InterruptFlag>) -> Result<(), SessionError> {
        let command_buffers = [self.command_buffer];
        let submit = vk::SubmitInfo::default().command_buffers(&command_buffers);
        let result = self
            .interop
            .with_video_queue(|queue| {
                // SAFETY: queue access is externally serialized by interop;
                // the command buffer is executable and fence is unsignaled.
                unsafe {
                    self.interop
                        .device()
                        .queue_submit(queue, &[submit], self.fence)
                }
            })
            .ok_or_else(|| {
                SessionError::Unsupported("renderer video queue disappeared".to_owned())
            })?;
        result.map_err(|result| error::vk_error("vkQueueSubmit", result))?;
        self.in_flight = true;
        let started = Instant::now();
        loop {
            if interrupt.is_set() {
                // Vulkan has no queue-submission cancellation primitive. The
                // caller must return promptly, while Drop quarantines resources
                // if this fence is still unsignaled.
                return Err(SessionError::Interrupted);
            }
            // SAFETY: the fence belongs to this device; the timeout is short
            // and finite so a driver that never signals cannot block forever.
            match unsafe {
                self.interop.device().wait_for_fences(
                    &[self.fence],
                    true,
                    FENCE_POLL.as_nanos() as u64,
                )
            } {
                Ok(()) => {
                    self.in_flight = false;
                    return Ok(());
                }
                Err(vk::Result::TIMEOUT) if started.elapsed() < FENCE_DEADLINE => {}
                Err(vk::Result::TIMEOUT) => {
                    return Err(SessionError::FenceTimeout {
                        milliseconds: FENCE_DEADLINE.as_millis() as u64,
                    });
                }
                Err(result) => {
                    return Err(error::vk_error("vkWaitForFences", result));
                }
            }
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
        if self
            .bitstream
            .as_ref()
            .is_some_and(|buffer| buffer.capacity >= size)
        {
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

    fn ensure_readback_capacity(&mut self, size: vk::DeviceSize) -> Result<(), SessionError> {
        if self
            .readback
            .as_ref()
            .is_some_and(|buffer| buffer.capacity >= size)
        {
            return Ok(());
        }
        let replacement = BufferResource::create(
            self.interop.instance(),
            self.interop.device(),
            self.interop.physical_device(),
            size.max(1),
            vk::BufferUsageFlags::TRANSFER_DST,
            None,
        )?;
        if let Some(mut old) = self.readback.replace(replacement) {
            old.destroy(self.interop.device());
        }
        Ok(())
    }

    fn read_planes(&self, layout: &PlaneCopyLayout) -> Result<DecodedPlanes, SessionError> {
        let buffer = self
            .readback
            .as_ref()
            .ok_or_else(|| SessionError::Unsupported("readback buffer is missing".to_owned()))?;
        let bytes = buffer.read(self.interop.device(), layout.byte_len)?;
        layout.unpack(&bytes)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if self.in_flight && self.fence != vk::Fence::null() {
            // SAFETY: querying this owned fence does not wait or mutate it.
            let finished =
                unsafe { self.interop.device().get_fence_status(self.fence) }.unwrap_or(false);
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
        if let Some(buffer) = &mut self.readback {
            buffer.destroy(device);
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
                (self.video_queue.fp().destroy_video_session_khr)(
                    device.handle(),
                    self.video_session,
                    ptr::null(),
                );
                self.video_session = vk::VideoSessionKHR::null();
            }
            for memory in self.session_memory.drain(..) {
                device.free_memory(memory, None);
            }
        }
    }
}

fn validate_extent(extent: vk::Extent2D, support: &ProbeSupport) -> Result<(), SessionError> {
    let min = support.capabilities.min_coded_extent;
    let max = support.capabilities.max_coded_extent;
    if extent.width < min.width
        || extent.height < min.height
        || extent.width > max.width
        || extent.height > max.height
    {
        return Err(SessionError::Unsupported(format!(
            "coded extent {}x{} is outside device range {}x{}..={}x{}",
            extent.width, extent.height, min.width, min.height, max.width, max.height
        )));
    }
    Ok(())
}

/// Returns the even allocation extent required by Vulkan's 4:2:0 image formats.
///
/// This padding applies only to image storage. Video session and picture
/// resources continue to use the exact AV1 coded dimensions.
pub(crate) fn backing_image_extent(
    coded_extent: vk::Extent2D,
) -> Result<vk::Extent2D, SessionError> {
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

fn validate_picture_extent(
    extent: vk::Extent2D,
    min: vk::Extent2D,
    max: vk::Extent2D,
) -> Result<(), SessionError> {
    if extent.width < min.width
        || extent.height < min.height
        || extent.width > max.width
        || extent.height > max.height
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
        value.checked_add(alignment - remainder).ok_or_else(|| {
            SessionError::InvalidSubmission("aligned bitstream size overflows u64".to_owned())
        })
    }
}
