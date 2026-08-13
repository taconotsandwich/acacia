use std::sync::Arc;

use acacia_rhi::{BufferHandle, RhiError, RhiResult, TransferCommand};
use ash::vk;

use super::{
    device::VulkanDevice,
    submission_lifetime::{RecordingResources, StagingBuffer},
    transfer_layout::{buffer_image_copy, image_copy},
};

pub(super) struct TransferRecorder<'a> {
    device: &'a VulkanDevice,
    command_buffer: vk::CommandBuffer,
    resources: &'a mut RecordingResources,
}

impl<'a> TransferRecorder<'a> {
    pub fn new(
        device: &'a VulkanDevice,
        command_buffer: vk::CommandBuffer,
        resources: &'a mut RecordingResources,
    ) -> Self {
        Self {
            device,
            command_buffer,
            resources,
        }
    }

    pub fn record(&mut self, command: &TransferCommand) -> RhiResult<()> {
        match command {
            TransferCommand::WriteBuffer {
                buffer,
                offset,
                data,
            } => self.write_buffer(*buffer, *offset, data),
            TransferCommand::WriteTexture {
                destination,
                layout,
                size,
                data,
            } => {
                let texture = self
                    .resources
                    .retain_texture(self.device, destination.texture)?;
                let region = buffer_image_copy(&texture.descriptor, *destination, *layout, *size)?;
                let staging = StagingBuffer::new(Arc::clone(&self.device.owner), data)?;
                // SAFETY: validation proved the destination range and usage, the barrier stream
                // placed the image in TRANSFER_DST_OPTIMAL, and both resources remain retained.
                unsafe {
                    self.device.owner.raw().cmd_copy_buffer_to_image(
                        self.command_buffer,
                        staging.value,
                        texture.value,
                        vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                        &[region],
                    );
                }
                self.resources.stage(staging);
                Ok(())
            }
            TransferCommand::CopyBufferToBuffer {
                source,
                source_offset,
                destination,
                destination_offset,
                size,
            } => self.copy_buffer(
                *source,
                *source_offset,
                *destination,
                *destination_offset,
                *size,
            ),
            TransferCommand::CopyBufferToTexture {
                source,
                destination,
                size,
            } => {
                let buffer = self.resources.retain_buffer(self.device, source.buffer)?;
                let texture = self
                    .resources
                    .retain_texture(self.device, destination.texture)?;
                let region =
                    buffer_image_copy(&texture.descriptor, *destination, source.layout, *size)?;
                // SAFETY: shared validation proved compatible source and destination ranges and
                // usages; barriers established the transfer layout and retained resources live.
                unsafe {
                    self.device.owner.raw().cmd_copy_buffer_to_image(
                        self.command_buffer,
                        buffer.value,
                        texture.value,
                        vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                        &[region],
                    );
                }
                Ok(())
            }
            TransferCommand::CopyTextureToBuffer {
                source,
                destination,
                size,
            } => {
                let texture = self.resources.retain_texture(self.device, source.texture)?;
                let buffer = self
                    .resources
                    .retain_buffer(self.device, destination.buffer)?;
                let region =
                    buffer_image_copy(&texture.descriptor, *source, destination.layout, *size)?;
                // SAFETY: shared validation proved compatible source and destination ranges and
                // usages; barriers established the transfer layout and retained resources live.
                unsafe {
                    self.device.owner.raw().cmd_copy_image_to_buffer(
                        self.command_buffer,
                        texture.value,
                        vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                        buffer.value,
                        &[region],
                    );
                }
                Ok(())
            }
            TransferCommand::CopyTextureToTexture {
                source,
                destination,
                size,
            } => {
                let source_texture = self.resources.retain_texture(self.device, source.texture)?;
                let destination_texture = self
                    .resources
                    .retain_texture(self.device, destination.texture)?;
                let region = image_copy(
                    &source_texture.descriptor,
                    *source,
                    &destination_texture.descriptor,
                    *destination,
                    *size,
                )?;
                // SAFETY: validation proved compatible non-overlapping image regions; barriers
                // supplied both transfer layouts and retained resources outlive execution.
                unsafe {
                    self.device.owner.raw().cmd_copy_image(
                        self.command_buffer,
                        source_texture.value,
                        vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                        destination_texture.value,
                        vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                        &[region],
                    );
                }
                Ok(())
            }
            TransferCommand::ClearBuffer {
                buffer,
                offset,
                size,
            } => {
                let buffer = self.resources.retain_buffer(self.device, *buffer)?;
                let size = size.unwrap_or(buffer.descriptor.size.saturating_sub(*offset));
                if size == 0 {
                    return Ok(());
                }
                // SAFETY: validation proved the aligned range and COPY_DST usage, the barrier
                // stream established transfer-write access, and buffer is retained until retire.
                unsafe {
                    self.device.owner.raw().cmd_fill_buffer(
                        self.command_buffer,
                        buffer.value,
                        *offset,
                        size,
                        0,
                    );
                }
                Ok(())
            }
            TransferCommand::ResolveQuerySet { .. } => Err(RhiError::Unsupported {
                operation: "Vulkan transfer ResolveQuerySet",
            }),
            TransferCommand::WriteTimestamp { .. } => Err(RhiError::Unsupported {
                operation: "Vulkan transfer WriteTimestamp",
            }),
        }
    }

    fn write_buffer(
        &mut self,
        destination: BufferHandle,
        destination_offset: u64,
        data: &[u8],
    ) -> RhiResult<()> {
        if data.is_empty() {
            return Ok(());
        }
        let destination = self.resources.retain_buffer(self.device, destination)?;
        let staging = StagingBuffer::new(Arc::clone(&self.device.owner), data)?;
        let region = vk::BufferCopy::default()
            .src_offset(0)
            .dst_offset(destination_offset)
            .size(data.len() as u64);
        // SAFETY: validation proved the destination span and COPY_DST usage; staging is a fresh
        // TRANSFER_SRC buffer and both allocations are retained until the fence signals.
        unsafe {
            self.device.owner.raw().cmd_copy_buffer(
                self.command_buffer,
                staging.value,
                destination.value,
                &[region],
            );
        }
        self.resources.stage(staging);
        Ok(())
    }

    fn copy_buffer(
        &mut self,
        source: BufferHandle,
        source_offset: u64,
        destination: BufferHandle,
        destination_offset: u64,
        size: u64,
    ) -> RhiResult<()> {
        if size == 0 {
            return Ok(());
        }
        let source = self.resources.retain_buffer(self.device, source)?;
        let destination = self.resources.retain_buffer(self.device, destination)?;
        let region = vk::BufferCopy::default()
            .src_offset(source_offset)
            .dst_offset(destination_offset)
            .size(size);
        // SAFETY: validation proved non-overlapping in-bounds ranges and transfer usages; the
        // barrier stream ordered access and both native buffers remain retained.
        unsafe {
            self.device.owner.raw().cmd_copy_buffer(
                self.command_buffer,
                source.value,
                destination.value,
                &[region],
            );
        }
        Ok(())
    }
}
