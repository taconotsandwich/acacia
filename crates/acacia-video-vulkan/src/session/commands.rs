use ash::vk;
use ash::vk::native::{StdVideoDecodeAV1PictureInfo, StdVideoDecodeAV1ReferenceInfo};

use super::error::{vk_error, SessionError};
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
    pub(super) output: PictureResourceRecord,
    pub(super) output_layout: vk::ImageLayout,
    pub(super) coded_extent: vk::Extent2D,
    pub(super) readback_buffer: vk::Buffer,
    pub(super) readback_layout: &'a PlaneCopyLayout,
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
        let reference_dpb_infos = record
            .references
            .iter()
            .map(|reference| {
                vk::VideoDecodeAV1DpbSlotInfoKHR::default().std_reference_info(&reference.info)
            })
            .collect::<Vec<_>>();
        let reference_slots = record
            .references
            .iter()
            .enumerate()
            .map(|(index, reference)| {
                let mut slot = vk::VideoReferenceSlotInfoKHR::default()
                    .slot_index(reference.slot_index as i32)
                    .picture_resource(&reference_resources[index]);
                slot.p_next = (&reference_dpb_infos[index]
                    as *const vk::VideoDecodeAV1DpbSlotInfoKHR<'_>)
                    .cast();
                slot
            })
            .collect::<Vec<_>>();

        let setup_resource = picture_resource(record.setup.resource, record.setup.extent);
        let setup_dpb_info =
            vk::VideoDecodeAV1DpbSlotInfoKHR::default().std_reference_info(&record.setup.info);
        let mut setup_slot = vk::VideoReferenceSlotInfoKHR::default()
            .slot_index(record.setup.slot_index as i32)
            .picture_resource(&setup_resource);
        setup_slot.p_next = (&setup_dpb_info as *const vk::VideoDecodeAV1DpbSlotInfoKHR<'_>).cast();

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
        let dst_resource = picture_resource(record.output, record.coded_extent);
        let mut decode_info = vk::VideoDecodeInfoKHR::default()
            .src_buffer(record.bitstream_buffer)
            .src_buffer_offset(0)
            .src_buffer_range(record.bitstream_range)
            .dst_picture_resource(dst_resource)
            .setup_reference_slot(&setup_slot)
            .reference_slots(&reference_slots);
        decode_info.p_next = (&mut av1_picture as *mut vk::VideoDecodeAV1PictureInfoKHR<'_>).cast();
        // SAFETY: all pNext structures, tile arrays, resources, and reference
        // arrays remain alive for vkCmdDecodeVideoKHR; their handles were made
        // for this session and command-buffer queue family.
        unsafe { (self.video_decode.fp().cmd_decode_video_khr)(self.command_buffer, &decode_info) };

        let end_info = vk::VideoEndCodingInfoKHR::default();
        // SAFETY: this exactly closes the video coding scope begun above.
        unsafe { (self.video_queue.fp().cmd_end_video_coding_khr)(self.command_buffer, &end_info) };
        if record.setup.resource.image != record.output.image
            || record.setup.resource.image_array_layer != record.output.image_array_layer
        {
            self.make_setup_reference_visible(record.setup.resource);
        }
        self.copy_picture_to_readback(
            record.output,
            record.output_layout,
            record.readback_buffer,
            record.readback_layout,
        );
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

    pub(super) fn record_existing(
        &self,
        resource: PictureResourceRecord,
        readback_buffer: vk::Buffer,
        layout: &PlaneCopyLayout,
    ) -> Result<(), SessionError> {
        self.begin()?;
        self.copy_picture_to_readback(
            resource,
            vk::ImageLayout::VIDEO_DECODE_DPB_KHR,
            readback_buffer,
            layout,
        );
        self.end()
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

    fn copy_picture_to_readback(
        &self,
        resource: PictureResourceRecord,
        video_layout: vk::ImageLayout,
        buffer: vk::Buffer,
        layout: &PlaneCopyLayout,
    ) {
        let to_transfer = image_barrier(
            resource.image_subresource(),
            video_layout,
            vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
            vk::PipelineStageFlags2::VIDEO_DECODE_KHR,
            vk::PipelineStageFlags2::TRANSFER,
            vk::AccessFlags2::VIDEO_DECODE_READ_KHR | vk::AccessFlags2::VIDEO_DECODE_WRITE_KHR,
            vk::AccessFlags2::TRANSFER_READ,
        );
        let to_transfer_barriers = [to_transfer];
        let to_transfer_dependency =
            vk::DependencyInfo::default().image_memory_barriers(&to_transfer_barriers);
        let regions = layout.regions_for_layer(resource.image_array_layer);
        // SAFETY: video coding has ended and the barrier covers the same image
        // subresource that decode produced.
        unsafe {
            self.pipeline_barrier2
                .record(self.command_buffer, &to_transfer_dependency);
            self.device.cmd_copy_image_to_buffer(
                self.command_buffer,
                resource.image,
                vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                buffer,
                &regions,
            );
        }
        let from_transfer = image_barrier(
            resource.image_subresource(),
            vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
            video_layout,
            vk::PipelineStageFlags2::TRANSFER,
            vk::PipelineStageFlags2::VIDEO_DECODE_KHR,
            vk::AccessFlags2::TRANSFER_READ,
            vk::AccessFlags2::VIDEO_DECODE_READ_KHR | vk::AccessFlags2::VIDEO_DECODE_WRITE_KHR,
        );
        let host_barrier = vk::BufferMemoryBarrier2::default()
            .src_stage_mask(vk::PipelineStageFlags2::TRANSFER)
            .src_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
            .dst_stage_mask(vk::PipelineStageFlags2::HOST)
            .dst_access_mask(vk::AccessFlags2::HOST_READ)
            .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .buffer(buffer)
            .offset(0)
            .size(layout.byte_len as u64);
        let host_barriers = [host_barrier];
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
