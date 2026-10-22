use acacia_rhi::{BufferHandle, QuerySetHandle, RhiResult, TransferCommand};
use ash::vk;

use super::{
    device::VulkanDevice,
    queries::query_result_flags,
    staging::PackedWrites,
    submission_lifetime::RecordingResources,
    transfer_layout::{buffer_image_copy, image_copy},
};

pub(super) struct TransferRecorder<'a> {
    device: &'a VulkanDevice,
    command_buffer: vk::CommandBuffer,
    resources: &'a mut RecordingResources,
    writes: &'a mut PackedWrites,
}

impl<'a> TransferRecorder<'a> {
    pub fn new(
        device: &'a VulkanDevice,
        command_buffer: vk::CommandBuffer,
        resources: &'a mut RecordingResources,
        writes: &'a mut PackedWrites,
    ) -> Self {
        Self {
            device,
            command_buffer,
            resources,
            writes,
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
                let staging = self
                    .device
                    .staging
                    .acquire(&self.device.owner, data.len() as u64)?;
                staging.write(0, data)?;
                self.device
                    .owner
                    .transfers
                    .staged_texture_write(data.len() as u64);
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
            TransferCommand::ResolveQuerySet {
                query_set,
                first_query,
                query_count,
                destination,
                destination_offset,
            } => self.resolve_query_set(
                *query_set,
                *first_query,
                *query_count,
                *destination,
                *destination_offset,
            ),
            TransferCommand::WriteTimestamp {
                query_set,
                query_index,
            } => self.write_timestamp(*query_set, *query_index),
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
        let (staging, staging_offset) = self.writes.push(data)?;
        self.device
            .owner
            .transfers
            .staged_buffer_write(data.len() as u64);
        let region = vk::BufferCopy::default()
            .src_offset(staging_offset)
            .dst_offset(destination_offset)
            .size(data.len() as u64);
        // SAFETY: validation proved the destination span and COPY_DST usage; the packed staging
        // is a TRANSFER_SRC buffer no pending submission uses, and the recording retains both.
        unsafe {
            self.device.owner.raw().cmd_copy_buffer(
                self.command_buffer,
                staging,
                destination.value,
                &[region],
            );
        }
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

    fn resolve_query_set(
        &mut self,
        query_set: QuerySetHandle,
        first_query: u32,
        query_count: u32,
        destination: BufferHandle,
        destination_offset: u64,
    ) -> RhiResult<()> {
        let query_set = self.resources.retain_query_set(self.device, query_set)?;
        let destination = self.resources.retain_buffer(self.device, destination)?;
        // SAFETY: shared validation proved the query and destination ranges and usage; the
        // barrier stream orders the transfer write, and both objects remain retained.
        unsafe {
            self.device.owner.raw().cmd_copy_query_pool_results(
                self.command_buffer,
                query_set.value,
                first_query,
                query_count,
                destination.value,
                destination_offset,
                8,
                query_result_flags(),
            );
        }
        Ok(())
    }

    fn write_timestamp(&mut self, query_set: QuerySetHandle, query_index: u32) -> RhiResult<()> {
        let query_set = self.resources.retain_query_set(self.device, query_set)?;
        // SAFETY: shared validation proved timestamp support, the pool type, and query index;
        // query_set remains retained until this command buffer completes.
        unsafe {
            self.device.owner.raw().cmd_write_timestamp(
                self.command_buffer,
                vk::PipelineStageFlags::BOTTOM_OF_PIPE,
                query_set.value,
                query_index,
            );
        }
        Ok(())
    }
}
