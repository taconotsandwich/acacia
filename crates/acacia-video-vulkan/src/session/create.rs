use std::ptr;

use acacia_gpu::VulkanInterop;
use ash::vk;
use ash::vk::native::StdVideoAV1SequenceHeader;

use super::commands::QueueHandoff;
use super::error;
use super::handoff::Handoff;
use super::profile::{av1_profile, video_profile};
use super::resources::{ImageResource, allocate_memory};
use super::{DPB_SLOT_COUNT, Session, SessionError};
use crate::probe::{DpbLayout, ImageFormat, OutputMode, Readback};

impl Session {
    /// Creates the VkVideoSessionKHR parent object.
    pub(super) fn create_video_session(&mut self) -> Result<(), SessionError> {
        let mut av1_profile = av1_profile();
        let profile = video_profile(&mut av1_profile);
        let create_info = vk::VideoSessionCreateInfoKHR::default()
            .queue_family_index(self.support.queue_family_index)
            .video_profile(&profile)
            .picture_format(self.support.picture_format.format)
            .max_coded_extent(self.request.max_coded_extent)
            .reference_picture_format(self.support.reference_format.format)
            .max_dpb_slots(self.request.max_dpb_slots)
            .max_active_reference_pictures(self.request.max_active_reference_pictures)
            .std_header_version(&self.support.capabilities.std_header_version);
        let mut handle = vk::VideoSessionKHR::null();
        // SAFETY: the checked device proc is invoked with a complete profile
        // chain and writable output handle; this Session assumes ownership on success.
        let result = unsafe {
            (self.video_queue.fp().create_video_session_khr)(
                self.interop.device().handle(),
                &create_info,
                ptr::null(),
                &mut handle,
            )
        };
        if result != vk::Result::SUCCESS {
            return Err(error::vk_error("vkCreateVideoSessionKHR", result));
        }
        self.video_session = handle;
        Ok(())
    }

    /// Allocates every indexed memory binding returned for the video session.
    pub(super) fn bind_video_session_memory(&mut self) -> Result<(), SessionError> {
        let requirements = self.video_session_requirements()?;
        let mut binds = Vec::with_capacity(requirements.len());
        for requirement in requirements {
            let (memory, _) = allocate_memory(
                self.interop.instance(),
                self.interop.device(),
                self.interop.physical_device(),
                requirement.memory_requirements,
                vk::MemoryPropertyFlags::empty(),
                vk::MemoryPropertyFlags::DEVICE_LOCAL,
            )?;
            self.session_memory.push(memory);
            binds.push(
                vk::BindVideoSessionMemoryInfoKHR::default()
                    .memory_bind_index(requirement.memory_bind_index)
                    .memory(memory)
                    .memory_offset(0)
                    .memory_size(requirement.memory_requirements.size),
            );
        }
        // SAFETY: each bind uses a distinct allocation satisfying the exact
        // requirement returned for its memoryBindIndex.
        let result = unsafe {
            (self.video_queue.fp().bind_video_session_memory_khr)(
                self.interop.device().handle(),
                self.video_session,
                binds.len() as u32,
                binds.as_ptr(),
            )
        };
        if result == vk::Result::SUCCESS {
            Ok(())
        } else {
            Err(error::vk_error("vkBindVideoSessionMemoryKHR", result))
        }
    }

    fn video_session_requirements(
        &self,
    ) -> Result<Vec<vk::VideoSessionMemoryRequirementsKHR<'static>>, SessionError> {
        let mut count = 0_u32;
        // SAFETY: the video session is live and count is a writable output.
        let first = unsafe {
            (self
                .video_queue
                .fp()
                .get_video_session_memory_requirements_khr)(
                self.interop.device().handle(),
                self.video_session,
                &mut count,
                ptr::null_mut(),
            )
        };
        if first != vk::Result::SUCCESS {
            return Err(error::vk_error(
                "vkGetVideoSessionMemoryRequirementsKHR(count)",
                first,
            ));
        }
        let mut requirements =
            vec![vk::VideoSessionMemoryRequirementsKHR::default(); count as usize];
        // SAFETY: the vector has one initialized writable element per reported
        // requirement and the video session remains live.
        let second = unsafe {
            (self
                .video_queue
                .fp()
                .get_video_session_memory_requirements_khr)(
                self.interop.device().handle(),
                self.video_session,
                &mut count,
                requirements.as_mut_ptr(),
            )
        };
        if second != vk::Result::SUCCESS {
            return Err(error::vk_error(
                "vkGetVideoSessionMemoryRequirementsKHR(values)",
                second,
            ));
        }
        requirements.truncate((count as usize).min(requirements.len()));
        Ok(requirements)
    }

    /// Creates AV1 session parameters from the parsed sequence header.
    pub(super) fn create_parameters(
        &mut self,
        sequence_header: &StdVideoAV1SequenceHeader,
    ) -> Result<(), SessionError> {
        let mut av1 = vk::VideoDecodeAV1SessionParametersCreateInfoKHR::default()
            .std_sequence_header(sequence_header);
        let create_info = vk::VideoSessionParametersCreateInfoKHR::default()
            .video_session(self.video_session)
            .push_next(&mut av1);
        let mut handle = vk::VideoSessionParametersKHR::null();
        // SAFETY: the sequence header and its Box-backed pointers remain valid
        // for the call; Vulkan copies session parameter data on success.
        let result = unsafe {
            (self.video_queue.fp().create_video_session_parameters_khr)(
                self.interop.device().handle(),
                &create_info,
                ptr::null(),
                &mut handle,
            )
        };
        if result != vk::Result::SUCCESS {
            return Err(error::vk_error("vkCreateVideoSessionParametersKHR", result));
        }
        self.parameters = handle;
        Ok(())
    }

    /// Allocates the selected nine-slot DPB layout and any distinct output.
    pub(super) fn create_images(&mut self) -> Result<(), SessionError> {
        // Pictures are read back from the decode output only. A distinct DPB
        // is never copied, so it is not a transfer source; a coinciding one is
        // the output.
        let dpb_usage = match self.support.output_mode {
            OutputMode::Distinct => vk::ImageUsageFlags::VIDEO_DECODE_DPB_KHR,
            OutputMode::Coincide => {
                vk::ImageUsageFlags::VIDEO_DECODE_DPB_KHR
                    | vk::ImageUsageFlags::VIDEO_DECODE_DST_KHR
                    | vk::ImageUsageFlags::TRANSFER_SRC
            }
        };
        match self.support.dpb_layout {
            DpbLayout::SeparateImages => {
                for _ in 0..DPB_SLOT_COUNT {
                    self.dpb.push(create_video_image(
                        &self.interop,
                        self.support.reference_format,
                        self.image_extent,
                        dpb_usage,
                        1,
                    )?);
                }
            }
            DpbLayout::LayeredImage => {
                self.dpb.push(create_video_image(
                    &self.interop,
                    self.support.reference_format,
                    self.image_extent,
                    dpb_usage,
                    DPB_SLOT_COUNT as u32,
                )?);
            }
        }
        if self.support.output_mode == OutputMode::Distinct {
            self.output = Some(create_video_image(
                &self.interop,
                self.support.picture_format,
                self.image_extent,
                vk::ImageUsageFlags::VIDEO_DECODE_DST_KHR | vk::ImageUsageFlags::TRANSFER_SRC,
                1,
            )?);
        }
        Ok(())
    }

    /// Creates the reusable command buffer, bounded-wait fence and, for a
    /// decode family that cannot transfer, the readback handoff.
    pub(super) fn create_command_objects(&mut self) -> Result<(), SessionError> {
        let pool_info = vk::CommandPoolCreateInfo::default()
            .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER)
            .queue_family_index(self.support.queue_family_index);
        // SAFETY: the queue family was validated by the probe and the returned
        // pool is owned by this session.
        self.command_pool = unsafe { self.interop.device().create_command_pool(&pool_info, None) }
            .map_err(|result| error::vk_error("vkCreateCommandPool", result))?;
        let allocate_info = vk::CommandBufferAllocateInfo::default()
            .command_pool(self.command_pool)
            .level(vk::CommandBufferLevel::PRIMARY)
            .command_buffer_count(1);
        // SAFETY: the command pool is live and externally owned by this session.
        let buffers = unsafe {
            self.interop
                .device()
                .allocate_command_buffers(&allocate_info)
        }
        .map_err(|result| error::vk_error("vkAllocateCommandBuffers", result))?;
        self.command_buffer = buffers.first().copied().ok_or_else(|| {
            SessionError::Unsupported("Vulkan returned no command buffer".to_owned())
        })?;
        // SAFETY: the create info contains no pointers and the fence is owned here.
        self.fence = unsafe {
            self.interop
                .device()
                .create_fence(&vk::FenceCreateInfo::default(), None)
        }
        .map_err(|result| error::vk_error("vkCreateFence", result))?;
        if let Readback::RenderQueue { family_index } = self.support.readback {
            self.handoff = Some(Handoff::create(
                self.interop.device(),
                self.command_pool,
                QueueHandoff {
                    decode_family: self.support.queue_family_index,
                    transfer_family: family_index,
                },
            )?);
        }
        Ok(())
    }
}

fn create_video_image(
    interop: &VulkanInterop,
    format: ImageFormat,
    extent: vk::Extent2D,
    usage: vk::ImageUsageFlags,
    array_layers: u32,
) -> Result<ImageResource, SessionError> {
    if !format.usage.contains(usage) {
        return Err(SessionError::Unsupported(format!(
            "video format {:?} reported usage {:?}, missing requested {:?}",
            format.format, format.usage, usage
        )));
    }
    let mut av1 = av1_profile();
    let profile = video_profile(&mut av1);
    let profiles = [profile];
    let mut profile_list = vk::VideoProfileListInfoKHR::default().profiles(&profiles);
    let create_info = vk::ImageCreateInfo::default()
        .flags(format.direct_create_flags())
        .image_type(format.image_type)
        .format(format.format)
        .extent(vk::Extent3D {
            width: extent.width,
            height: extent.height,
            depth: 1,
        })
        .mip_levels(1)
        .array_layers(array_layers)
        .samples(vk::SampleCountFlags::TYPE_1)
        .tiling(format.tiling)
        .usage(usage)
        .sharing_mode(vk::SharingMode::EXCLUSIVE)
        .initial_layout(vk::ImageLayout::UNDEFINED)
        .push_next(&mut profile_list);
    ImageResource::create(
        interop.instance(),
        interop.device(),
        interop.physical_device(),
        &create_info,
        |image| {
            (0..array_layers)
                .map(|base_array_layer| {
                    vk::ImageViewCreateInfo::default()
                        .image(image)
                        .view_type(vk::ImageViewType::TYPE_2D)
                        .format(format.format)
                        .components(format.component_mapping)
                        .subresource_range(
                            vk::ImageSubresourceRange::default()
                                .aspect_mask(vk::ImageAspectFlags::COLOR)
                                .base_mip_level(0)
                                .level_count(1)
                                .base_array_layer(base_array_layer)
                                .layer_count(1),
                        )
                })
                .collect()
        },
    )
}
