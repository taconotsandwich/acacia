use ash::vk;
use ash::vk::native::{StdVideoDecodeAV1PictureInfo, StdVideoDecodeAV1ReferenceInfo};

use super::error::{SessionError, vk_error};
use super::readback::PlaneCopyLayout;
use crate::barrier::PipelineBarrier2;

#[derive(Clone, Copy)]
pub(super) struct PictureResourceRecord {
    pub(super) image: vk::Image,
    pub(super) view: vk::ImageView,
    /// Layer index relative to the bound image view's subresource range.
    pub(super) picture_base_array_layer: u32,
    /// Absolute image layer used by barriers and transfer commands.
    pub(super) image_array_layer: u32,
}

impl PictureResourceRecord {
    fn image_subresource(self) -> ImageSubresourceRecord {
        ImageSubresourceRecord {
            image: self.image,
            base_array_layer: self.image_array_layer,
            layer_count: 1,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct ImageSubresourceRecord {
    pub(super) image: vk::Image,
    pub(super) base_array_layer: u32,
    pub(super) layer_count: u32,
}

#[derive(Clone, Copy)]
pub(super) struct ReferenceRecord {
    pub(super) slot_index: usize,
    pub(super) resource: PictureResourceRecord,
    pub(super) info: StdVideoDecodeAV1ReferenceInfo,
    pub(super) extent: vk::Extent2D,
}

/// A decoded picture and the host-visible buffer it is copied into.
#[derive(Clone, Copy)]
pub(super) struct ReadbackRecord<'a> {
    pub(super) resource: PictureResourceRecord,
    /// The layout video coding leaves the picture in, and expects it back in.
    pub(super) video_layout: vk::ImageLayout,
    pub(super) buffer: vk::Buffer,
    pub(super) layout: &'a PlaneCopyLayout,
}

/// The queue families a picture moves between when the decode family cannot
/// transfer: released to `transfer` for the copy, then released back.
#[derive(Clone, Copy)]
pub(super) struct QueueHandoff {
    pub(super) decode_family: u32,
    pub(super) transfer_family: u32,
}

pub(super) struct DecodeRecord<'a> {
    pub(super) bitstream_buffer: vk::Buffer,
    pub(super) bitstream_range: vk::DeviceSize,
    pub(super) picture_info: &'a StdVideoDecodeAV1PictureInfo,
    pub(super) frame_header_offset: u32,
    pub(super) tile_offsets: &'a [u32],
    pub(super) tile_sizes: &'a [u32],
    pub(super) reference_name_slots: [i32; vk::MAX_VIDEO_AV1_REFERENCES_PER_FRAME_KHR],
    pub(super) references: &'a [ReferenceRecord],
    pub(super) setup: ReferenceRecord,
    /// The decode output, which is also the picture read back.
    pub(super) readback: ReadbackRecord<'a>,
    pub(super) coded_extent: vk::Extent2D,
    pub(super) initialize_dpb_images: &'a [ImageSubresourceRecord],
    pub(super) initialize_output_image: Option<vk::Image>,
    pub(super) reset_session: bool,
}

pub(super) struct CommandRecorder<'a> {
    pub(super) device: &'a ash::Device,
    pub(super) pipeline_barrier2: PipelineBarrier2,
    pub(super) video_queue: &'a ash::khr::video_queue::Device,
    pub(super) video_decode: &'a ash::khr::video_decode_queue::Device,
    pub(super) command_buffer: vk::CommandBuffer,
    pub(super) video_session: vk::VideoSessionKHR,
    pub(super) parameters: vk::VideoSessionParametersKHR,
    /// Present when the decode family cannot transfer.
    pub(super) handoff: Option<QueueHandoff>,
}

impl CommandRecorder<'_> {
    pub(super) fn record_decode(&self, record: &DecodeRecord<'_>) -> Result<(), SessionError> {
        self.begin()?;
        self.initialize_images(record.initialize_dpb_images, record.initialize_output_image);
        self.make_host_bitstream_visible(record.bitstream_buffer, record.bitstream_range);

        let reference_resources = record
            .references
            .iter()
            .map(|reference| picture_resource(reference.resource, reference.extent))
            .collect::<Vec<_>>();
        let mut reference_dpb_infos = record
            .references
            .iter()
            .map(|reference| {
                vk::VideoDecodeAV1DpbSlotInfoKHR::default().std_reference_info(&reference.info)
            })
            .collect::<Vec<_>>();
        let reference_slots = record
            .references
            .iter()
            .zip(&reference_resources)
            .zip(&mut reference_dpb_infos)
            .map(|((reference, resource), dpb_info)| {
                vk::VideoReferenceSlotInfoKHR::default()
                    .slot_index(reference.slot_index as i32)
                    .picture_resource(resource)
                    .push_next(dpb_info)
            })
            .collect::<Vec<_>>();

        let setup_resource = picture_resource(record.setup.resource, record.setup.extent);
        let mut setup_dpb_info =
            vk::VideoDecodeAV1DpbSlotInfoKHR::default().std_reference_info(&record.setup.info);
        let setup_slot = vk::VideoReferenceSlotInfoKHR::default()
            .slot_index(record.setup.slot_index as i32)
            .picture_resource(&setup_resource)
            .push_next(&mut setup_dpb_info);

        // The setup picture is a DPB resource binding too. A negative slot
        // index binds its previously unassociated image subresource into the
        // coding scope; `setup_slot` gives it the real slot during decode.
        let setup_binding = vk::VideoReferenceSlotInfoKHR::default()
            .slot_index(-1)
            .picture_resource(&setup_resource);
        let mut begin_slots = reference_slots.clone();
        begin_slots.push(setup_binding);
        let begin_info = vk::VideoBeginCodingInfoKHR::default()
            .video_session(self.video_session)
            .video_session_parameters(self.parameters)
            .reference_slots(&begin_slots);
        // SAFETY: every pointer reachable from `begin_info`, including the
        // setup and active-reference records, remains alive until the recording
        // call returns; the checked extension proc belongs to this device.
        unsafe {
            (self.video_queue.fp().cmd_begin_video_coding_khr)(self.command_buffer, &begin_info)
        };
        if record.reset_session {
            let control = vk::VideoCodingControlInfoKHR::default()
                .flags(vk::VideoCodingControlFlagsKHR::RESET);
            // SAFETY: video coding is active in this command buffer and the
            // control structure contains no borrowed variable-length data.
            unsafe {
                (self.video_queue.fp().cmd_control_video_coding_khr)(self.command_buffer, &control)
            };
        }

        let mut av1_picture = vk::VideoDecodeAV1PictureInfoKHR::default()
            .std_picture_info(record.picture_info)
            .reference_name_slot_indices(record.reference_name_slots)
            .frame_header_offset(record.frame_header_offset)
            .tile_offsets(record.tile_offsets)
            .tile_sizes(record.tile_sizes);
        let output = record.readback.resource;
        let dst_resource = picture_resource(output, record.coded_extent);
        let decode_info = vk::VideoDecodeInfoKHR::default()
            .src_buffer(record.bitstream_buffer)
            .src_buffer_offset(0)
            .src_buffer_range(record.bitstream_range)
            .dst_picture_resource(dst_resource)
            .setup_reference_slot(&setup_slot)
            .reference_slots(&reference_slots)
            .push_next(&mut av1_picture);
        // SAFETY: all pNext structures, tile arrays, resources, and reference
        // arrays remain alive for vkCmdDecodeVideoKHR; their handles were made
        // for this session and command-buffer queue family.
        unsafe { (self.video_decode.fp().cmd_decode_video_khr)(self.command_buffer, &decode_info) };

        let end_info = vk::VideoEndCodingInfoKHR::default();
        // SAFETY: this exactly closes the video coding scope begun above.
        unsafe { (self.video_queue.fp().cmd_end_video_coding_khr)(self.command_buffer, &end_info) };
        if record.setup.resource.image != output.image
            || record.setup.resource.image_array_layer != output.image_array_layer
        {
            self.make_setup_reference_visible(record.setup.resource);
        }
        self.read_back_or_release(record.readback);
        self.end()
    }

    fn make_setup_reference_visible(&self, resource: PictureResourceRecord) {
        let barrier = image_barrier(
            resource.image_subresource(),
            vk::ImageLayout::VIDEO_DECODE_DPB_KHR,
            vk::ImageLayout::VIDEO_DECODE_DPB_KHR,
            vk::PipelineStageFlags2::VIDEO_DECODE_KHR,
            vk::PipelineStageFlags2::VIDEO_DECODE_KHR,
            vk::AccessFlags2::VIDEO_DECODE_WRITE_KHR,
            vk::AccessFlags2::VIDEO_DECODE_READ_KHR | vk::AccessFlags2::VIDEO_DECODE_WRITE_KHR,
        );
        let barriers = [barrier];
        let dependency = vk::DependencyInfo::default().image_memory_barriers(&barriers);
        // SAFETY: decode has ended, and this same-layout dependency makes the
        // setup write visible before a later coding scope reads or reuses it.
        unsafe {
            self.pipeline_barrier2
                .record(self.command_buffer, &dependency)
        };
    }

    pub(super) fn record_existing(&self, readback: ReadbackRecord<'_>) -> Result<(), SessionError> {
        self.begin()?;
        self.read_back_or_release(readback);
        self.end()
    }

    /// On the transfer family: acquires a picture the decode queue released,
    /// copies it, and releases it back for later decodes to reference.
    pub(super) fn record_handoff_copy(
        &self,
        readback: ReadbackRecord<'_>,
        handoff: QueueHandoff,
    ) -> Result<(), SessionError> {
        self.begin()?;
        // The acquire's first scope is the stage the semaphore wait blocks, so
        // the layout transition runs after the decode queue's release.
        let acquire = image_barrier(
            readback.resource.image_subresource(),
            readback.video_layout,
            vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
            vk::PipelineStageFlags2::TRANSFER,
            vk::PipelineStageFlags2::TRANSFER,
            vk::AccessFlags2::NONE,
            vk::AccessFlags2::TRANSFER_READ,
        )
        .src_queue_family_index(handoff.decode_family)
        .dst_queue_family_index(handoff.transfer_family);
        let acquire_barriers = [acquire];
        let acquire_dependency =
            vk::DependencyInfo::default().image_memory_barriers(&acquire_barriers);
        // SAFETY: the matching release was recorded on the decode queue, whose
        // submission signals the semaphore this command buffer's batch waits on.
        unsafe {
            self.pipeline_barrier2
                .record(self.command_buffer, &acquire_dependency)
        };
        self.copy_to_buffer(readback);
        let release = image_barrier(
            readback.resource.image_subresource(),
            vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
            readback.video_layout,
            vk::PipelineStageFlags2::TRANSFER,
            vk::PipelineStageFlags2::NONE,
            vk::AccessFlags2::NONE,
            vk::AccessFlags2::NONE,
        )
        .src_queue_family_index(handoff.transfer_family)
        .dst_queue_family_index(handoff.decode_family);
        let image_barriers = [release];
        let host_barriers = [host_read_barrier(readback)];
        let dependency = vk::DependencyInfo::default()
            .buffer_memory_barriers(&host_barriers)
            .image_memory_barriers(&image_barriers);
        // SAFETY: the copy precedes these barriers in this command buffer; the
        // release names the same subresource and layouts as the decode queue's
        // acquire that follows it.
        unsafe {
            self.pipeline_barrier2
                .record(self.command_buffer, &dependency)
        };
        self.end()
    }

    /// On the decode family: acquires the picture the transfer family released
    /// back, in the layout video coding left it in.
    pub(super) fn record_handoff_return(
        &self,
        readback: ReadbackRecord<'_>,
        handoff: QueueHandoff,
    ) -> Result<(), SessionError> {
        self.begin()?;
        let acquire = image_barrier(
            readback.resource.image_subresource(),
            vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
            readback.video_layout,
            vk::PipelineStageFlags2::ALL_COMMANDS,
            vk::PipelineStageFlags2::VIDEO_DECODE_KHR,
            vk::AccessFlags2::NONE,
            vk::AccessFlags2::VIDEO_DECODE_READ_KHR | vk::AccessFlags2::VIDEO_DECODE_WRITE_KHR,
        )
        .src_queue_family_index(handoff.transfer_family)
        .dst_queue_family_index(handoff.decode_family);
        let barriers = [acquire];
        let dependency = vk::DependencyInfo::default().image_memory_barriers(&barriers);
        // SAFETY: the matching release was recorded on the transfer family,
        // whose submission signals the semaphore this batch waits on.
        unsafe {
            self.pipeline_barrier2
                .record(self.command_buffer, &dependency)
        };
        self.end()
    }

    /// Copies the picture on this queue, or releases it to the transfer family
    /// when this one cannot copy.
    fn read_back_or_release(&self, readback: ReadbackRecord<'_>) {
        let Some(handoff) = self.handoff else {
            self.copy_picture_to_readback(readback);
            return;
        };
        let release = image_barrier(
            readback.resource.image_subresource(),
            readback.video_layout,
            vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
            vk::PipelineStageFlags2::VIDEO_DECODE_KHR,
            vk::PipelineStageFlags2::NONE,
            vk::AccessFlags2::VIDEO_DECODE_READ_KHR | vk::AccessFlags2::VIDEO_DECODE_WRITE_KHR,
            vk::AccessFlags2::NONE,
        )
        .src_queue_family_index(handoff.decode_family)
        .dst_queue_family_index(handoff.transfer_family);
        let barriers = [release];
        let dependency = vk::DependencyInfo::default().image_memory_barriers(&barriers);
        // SAFETY: video coding has ended; the transfer family's acquire names
        // the same subresource and layouts after waiting for this submission.
        unsafe {
            self.pipeline_barrier2
                .record(self.command_buffer, &dependency)
        };
    }

    fn begin(&self) -> Result<(), SessionError> {
        let begin = vk::CommandBufferBeginInfo::default()
            .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
        // SAFETY: the command pool was reset, this primary command buffer is
        // idle, and the begin structure remains alive for the call.
        unsafe {
            self.device
                .begin_command_buffer(self.command_buffer, &begin)
        }
        .map_err(|result| vk_error("vkBeginCommandBuffer", result))
    }

    fn end(&self) -> Result<(), SessionError> {
        // SAFETY: all command scopes have been closed and the command buffer is
        // currently in the recording state.
        unsafe { self.device.end_command_buffer(self.command_buffer) }
            .map_err(|result| vk_error("vkEndCommandBuffer", result))
    }

    fn initialize_images(
        &self,
        dpb_images: &[ImageSubresourceRecord],
        output_image: Option<vk::Image>,
    ) {
        let mut barriers = dpb_images
            .iter()
            .map(|resource| {
                image_barrier(
                    *resource,
                    vk::ImageLayout::UNDEFINED,
                    vk::ImageLayout::VIDEO_DECODE_DPB_KHR,
                    vk::PipelineStageFlags2::TOP_OF_PIPE,
                    vk::PipelineStageFlags2::VIDEO_DECODE_KHR,
                    vk::AccessFlags2::empty(),
                    vk::AccessFlags2::VIDEO_DECODE_READ_KHR
                        | vk::AccessFlags2::VIDEO_DECODE_WRITE_KHR,
                )
            })
            .collect::<Vec<_>>();
        if let Some(image) = output_image {
            barriers.push(image_barrier(
                ImageSubresourceRecord {
                    image,
                    base_array_layer: 0,
                    layer_count: 1,
                },
                vk::ImageLayout::UNDEFINED,
                vk::ImageLayout::VIDEO_DECODE_DST_KHR,
                vk::PipelineStageFlags2::TOP_OF_PIPE,
                vk::PipelineStageFlags2::VIDEO_DECODE_KHR,
                vk::AccessFlags2::empty(),
                vk::AccessFlags2::VIDEO_DECODE_WRITE_KHR,
            ));
        }
        if barriers.is_empty() {
            return;
        }
        let dependency = vk::DependencyInfo::default().image_memory_barriers(&barriers);
        // SAFETY: each image is private to this session, starts in UNDEFINED,
        // and the synchronization2 barriers cover every declared DPB layer.
        unsafe {
            self.pipeline_barrier2
                .record(self.command_buffer, &dependency)
        };
    }

    fn make_host_bitstream_visible(&self, buffer: vk::Buffer, size: vk::DeviceSize) {
        let barrier = vk::BufferMemoryBarrier2::default()
            .src_stage_mask(vk::PipelineStageFlags2::HOST)
            .src_access_mask(vk::AccessFlags2::HOST_WRITE)
            .dst_stage_mask(vk::PipelineStageFlags2::VIDEO_DECODE_KHR)
            .dst_access_mask(vk::AccessFlags2::VIDEO_DECODE_READ_KHR)
            .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .buffer(buffer)
            .offset(0)
            .size(size);
        let barriers = [barrier];
        let dependency = vk::DependencyInfo::default().buffer_memory_barriers(&barriers);
        // SAFETY: the host write is complete before submission and this barrier
        // covers the exact buffer range consumed by video decode.
        unsafe {
            self.pipeline_barrier2
                .record(self.command_buffer, &dependency)
        };
    }

    fn copy_picture_to_readback(&self, readback: ReadbackRecord<'_>) {
        let to_transfer = image_barrier(
            readback.resource.image_subresource(),
            readback.video_layout,
            vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
            vk::PipelineStageFlags2::VIDEO_DECODE_KHR,
            vk::PipelineStageFlags2::TRANSFER,
            vk::AccessFlags2::VIDEO_DECODE_READ_KHR | vk::AccessFlags2::VIDEO_DECODE_WRITE_KHR,
            vk::AccessFlags2::TRANSFER_READ,
        );
        let to_transfer_barriers = [to_transfer];
        let to_transfer_dependency =
            vk::DependencyInfo::default().image_memory_barriers(&to_transfer_barriers);
        // SAFETY: video coding has ended and the barrier covers the same image
        // subresource that decode produced.
        unsafe {
            self.pipeline_barrier2
                .record(self.command_buffer, &to_transfer_dependency);
        }
        self.copy_to_buffer(readback);
        let from_transfer = image_barrier(
            readback.resource.image_subresource(),
            vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
            readback.video_layout,
            vk::PipelineStageFlags2::TRANSFER,
            vk::PipelineStageFlags2::VIDEO_DECODE_KHR,
            vk::AccessFlags2::TRANSFER_READ,
            vk::AccessFlags2::VIDEO_DECODE_READ_KHR | vk::AccessFlags2::VIDEO_DECODE_WRITE_KHR,
        );
        let host_barriers = [host_read_barrier(readback)];
        let image_barriers = [from_transfer];
        let dependency = vk::DependencyInfo::default()
            .buffer_memory_barriers(&host_barriers)
            .image_memory_barriers(&image_barriers);
        // SAFETY: the copy command precedes these barriers in the same command
        // buffer; both destination resources and ranges remain alive.
        unsafe {
            self.pipeline_barrier2
                .record(self.command_buffer, &dependency)
        };
    }

    fn copy_to_buffer(&self, readback: ReadbackRecord<'_>) {
        let regions = readback
            .layout
            .regions_for_layer(readback.resource.image_array_layer);
        // SAFETY: a barrier recorded before this copy moved the picture to
        // TRANSFER_SRC_OPTIMAL on this queue, and the regions fit the buffer.
        unsafe {
            self.device.cmd_copy_image_to_buffer(
                self.command_buffer,
                readback.resource.image,
                vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                readback.buffer,
                &regions,
            );
        }
    }
}

/// Makes the copy's writes to the readback buffer visible to the host.
fn host_read_barrier(readback: ReadbackRecord<'_>) -> vk::BufferMemoryBarrier2<'static> {
    vk::BufferMemoryBarrier2::default()
        .src_stage_mask(vk::PipelineStageFlags2::TRANSFER)
        .src_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
        .dst_stage_mask(vk::PipelineStageFlags2::HOST)
        .dst_access_mask(vk::AccessFlags2::HOST_READ)
        .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .buffer(readback.buffer)
        .offset(0)
        .size(readback.layout.byte_len as u64)
}

fn picture_resource(
    resource: PictureResourceRecord,
    extent: vk::Extent2D,
) -> vk::VideoPictureResourceInfoKHR<'static> {
    vk::VideoPictureResourceInfoKHR::default()
        .coded_offset(vk::Offset2D::default())
        .coded_extent(extent)
        .base_array_layer(resource.picture_base_array_layer)
        .image_view_binding(resource.view)
}

fn image_barrier(
    resource: ImageSubresourceRecord,
    old_layout: vk::ImageLayout,
    new_layout: vk::ImageLayout,
    src_stage: vk::PipelineStageFlags2,
    dst_stage: vk::PipelineStageFlags2,
    src_access: vk::AccessFlags2,
    dst_access: vk::AccessFlags2,
) -> vk::ImageMemoryBarrier2<'static> {
    vk::ImageMemoryBarrier2::default()
        .src_stage_mask(src_stage)
        .src_access_mask(src_access)
        .dst_stage_mask(dst_stage)
        .dst_access_mask(dst_access)
        .old_layout(old_layout)
        .new_layout(new_layout)
        .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .image(resource.image)
        .subresource_range(
            vk::ImageSubresourceRange::default()
                .aspect_mask(vk::ImageAspectFlags::COLOR)
                .base_mip_level(0)
                .level_count(1)
                .base_array_layer(resource.base_array_layer)
                .layer_count(resource.layer_count),
        )
}
