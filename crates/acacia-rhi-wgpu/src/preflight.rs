use acacia_rhi::{
    BufferTextureCopyView, BufferUsages, FrameOperation, OrderedSubmission, RhiError, RhiResult,
    TextureCopyView, TextureUsages, TransferCommand, TransferPacket,
};

use crate::{
    device::{NativeBuffer, NativeTexture, WgpuDevice},
    transfer_validation::{
        validate_texel_layout, validate_texture_range, validate_texture_to_texture,
        TextureBufferSide,
    },
};

impl WgpuDevice {
    pub(crate) fn preflight_submission(&self, submission: &OrderedSubmission) -> RhiResult<()> {
        for command_packet in &submission.packets {
            for operation in &command_packet.operations {
                match operation {
                    FrameOperation::Transfer(packet) => self.preflight_transfer(packet)?,
                    FrameOperation::Compute(packet) => self.preflight_compute(packet)?,
                    FrameOperation::Render(packet) => self.preflight_render(packet)?,
                }
            }
        }
        Ok(())
    }

    fn preflight_transfer(&self, packet: &TransferPacket) -> RhiResult<()> {
        for command in &packet.commands {
            match command {
                TransferCommand::WriteBuffer {
                    buffer,
                    offset,
                    data,
                } => {
                    if !offset.is_multiple_of(wgpu::COPY_BUFFER_ALIGNMENT)
                        || !(data.len() as u64).is_multiple_of(wgpu::COPY_BUFFER_ALIGNMENT)
                    {
                        return Err(invalid(
                            "buffer writes require four-byte aligned offsets and lengths",
                        ));
                    }
                    self.check_buffer_range(
                        *buffer,
                        *offset,
                        data.len() as u64,
                        BufferUsages::COPY_DST,
                    )?;
                }
                TransferCommand::WriteTexture {
                    destination,
                    layout,
                    size,
                    data,
                } => {
                    let texture =
                        self.check_texture(*destination, *size, TextureUsages::COPY_DST)?;
                    validate_texel_layout(
                        &texture,
                        *destination,
                        *layout,
                        *size,
                        data.len() as u64,
                        false,
                        TextureBufferSide::Destination,
                    )?;
                }
                TransferCommand::CopyBufferToBuffer {
                    source,
                    source_offset,
                    destination,
                    destination_offset,
                    size,
                } => {
                    if !source_offset.is_multiple_of(wgpu::COPY_BUFFER_ALIGNMENT)
                        || !destination_offset.is_multiple_of(wgpu::COPY_BUFFER_ALIGNMENT)
                        || !size.is_multiple_of(wgpu::COPY_BUFFER_ALIGNMENT)
                    {
                        return Err(invalid(
                            "buffer copies require four-byte aligned offsets and sizes",
                        ));
                    }
                    if source == destination
                        && ranges_overlap(*source_offset, *size, *destination_offset, *size)
                    {
                        return Err(invalid("source and destination buffer copy ranges overlap"));
                    }
                    self.check_buffer_range(
                        *source,
                        *source_offset,
                        *size,
                        BufferUsages::COPY_SRC,
                    )?;
                    self.check_buffer_range(
                        *destination,
                        *destination_offset,
                        *size,
                        BufferUsages::COPY_DST,
                    )?;
                }
                TransferCommand::CopyBufferToTexture {
                    source,
                    destination,
                    size,
                } => {
                    let texture =
                        self.check_texture(*destination, *size, TextureUsages::COPY_DST)?;
                    self.check_buffer_copy(
                        *source,
                        *destination,
                        *size,
                        BufferUsages::COPY_SRC,
                        &texture,
                        TextureBufferSide::Destination,
                    )?;
                }
                TransferCommand::CopyTextureToBuffer {
                    source,
                    destination,
                    size,
                } => {
                    let texture = self.check_texture(*source, *size, TextureUsages::COPY_SRC)?;
                    self.check_buffer_copy(
                        *destination,
                        *source,
                        *size,
                        BufferUsages::COPY_DST,
                        &texture,
                        TextureBufferSide::Source,
                    )?;
                }
                TransferCommand::CopyTextureToTexture {
                    source,
                    destination,
                    size,
                } => {
                    let source_texture =
                        self.check_texture(*source, *size, TextureUsages::COPY_SRC)?;
                    let destination_texture =
                        self.check_texture(*destination, *size, TextureUsages::COPY_DST)?;
                    validate_texture_to_texture(
                        &source_texture,
                        *source,
                        &destination_texture,
                        *destination,
                        *size,
                    )?;
                }
                TransferCommand::ClearBuffer {
                    buffer,
                    offset,
                    size,
                } => {
                    let native = self.buffers.lock().get_cloned(*buffer)?;
                    require_usage(
                        native.descriptor.usage,
                        BufferUsages::COPY_DST,
                        "clear buffer",
                    )?;
                    let length = size.unwrap_or(native.descriptor.size.saturating_sub(*offset));
                    if !offset.is_multiple_of(wgpu::COPY_BUFFER_ALIGNMENT)
                        || !length.is_multiple_of(wgpu::COPY_BUFFER_ALIGNMENT)
                    {
                        return Err(invalid(
                            "buffer clears require four-byte aligned offsets and sizes",
                        ));
                    }
                    validate_range(native.descriptor.size, *offset, length, "clear buffer")?;
                }
                TransferCommand::ResolveQuerySet {
                    query_set,
                    first_query,
                    query_count,
                    destination,
                    destination_offset,
                } => {
                    let query = self.query_sets.lock().get_cloned(*query_set)?;
                    if *query_count == 0
                        || first_query
                            .checked_add(*query_count)
                            .is_none_or(|end| end > query.descriptor.count)
                    {
                        return Err(invalid("query range is out of bounds"));
                    }
                    validate_query_resolve_offset(*destination_offset)?;
                    self.check_buffer_range(
                        *destination,
                        *destination_offset,
                        u64::from(*query_count) * 8,
                        BufferUsages::QUERY_RESOLVE,
                    )?;
                }
                TransferCommand::WriteTimestamp {
                    query_set,
                    query_index,
                } => {
                    if !self
                        .info
                        .capabilities
                        .features
                        .contains(acacia_rhi::GraphicsFeatures::TIMESTAMP_QUERY_INSIDE_ENCODERS)
                    {
                        return Err(RhiError::RequiredFeatureMissing {
                            feature: "TIMESTAMP_QUERY_INSIDE_ENCODERS",
                        });
                    }
                    let query = self.query_sets.lock().get_cloned(*query_set)?;
                    if query.descriptor.ty != acacia_rhi::QueryType::Timestamp
                        || *query_index >= query.descriptor.count
                    {
                        return Err(invalid("timestamp query is invalid"));
                    }
                }
            }
        }
        Ok(())
    }

    pub(crate) fn check_timestamp_writes(
        &self,
        writes: acacia_rhi::TimestampWrites,
    ) -> RhiResult<()> {
        if !self
            .info
            .capabilities
            .features
            .contains(acacia_rhi::GraphicsFeatures::TIMESTAMP_QUERY)
        {
            return Err(RhiError::RequiredFeatureMissing {
                feature: "TIMESTAMP_QUERY",
            });
        }
        let query = self.query_sets.lock().get_cloned(writes.query_set)?;
        if query.descriptor.ty != acacia_rhi::QueryType::Timestamp {
            return Err(invalid("pass timestamps require a timestamp query set"));
        }
        for index in [writes.beginning_of_pass, writes.end_of_pass]
            .into_iter()
            .flatten()
        {
            if index >= query.descriptor.count {
                return Err(invalid("timestamp query index is out of bounds"));
            }
        }
        if writes.beginning_of_pass.is_some() && writes.beginning_of_pass == writes.end_of_pass {
            return Err(invalid(
                "beginning and end pass timestamps must use different queries",
            ));
        }
        Ok(())
    }

    pub(crate) fn check_slice(
        &self,
        slice: acacia_rhi::BufferSlice,
        usage: BufferUsages,
    ) -> RhiResult<()> {
        self.check_buffer_not_mapped(slice.buffer)?;
        let buffer = self.buffers.lock().get_cloned(slice.buffer)?;
        require_usage(buffer.descriptor.usage, usage, "buffer slice")?;
        let size = slice
            .size
            .unwrap_or(buffer.descriptor.size.saturating_sub(slice.offset));
        validate_range(buffer.descriptor.size, slice.offset, size, "buffer slice")
    }

    pub(crate) fn check_buffer_range(
        &self,
        handle: acacia_rhi::BufferHandle,
        offset: u64,
        size: u64,
        usage: BufferUsages,
    ) -> RhiResult<NativeBuffer> {
        self.check_buffer_not_mapped(handle)?;
        let buffer = self.buffers.lock().get_cloned(handle)?;
        require_usage(buffer.descriptor.usage, usage, "buffer operation")?;
        validate_range(buffer.descriptor.size, offset, size, "buffer operation")?;
        Ok(buffer)
    }

    fn check_buffer_copy(
        &self,
        view: BufferTextureCopyView,
        texture_view: TextureCopyView,
        size: acacia_rhi::Extent3d,
        usage: BufferUsages,
        texture: &NativeTexture,
        side: TextureBufferSide,
    ) -> RhiResult<()> {
        self.check_buffer_not_mapped(view.buffer)?;
        let buffer = self.buffers.lock().get_cloned(view.buffer)?;
        require_usage(buffer.descriptor.usage, usage, "buffer-texture copy")?;
        validate_texel_layout(
            texture,
            texture_view,
            view.layout,
            size,
            buffer.descriptor.size,
            true,
            side,
        )
    }

    pub(crate) fn check_buffer_not_mapped(
        &self,
        handle: acacia_rhi::BufferHandle,
    ) -> RhiResult<()> {
        if self.active_readbacks.lock().contains(&handle.to_bits()) {
            return Err(RhiError::InvalidDescriptor {
                object: "compiled frame",
                reason: "submission references a buffer with an active readback".into(),
            });
        }
        Ok(())
    }

    fn check_texture(
        &self,
        view: TextureCopyView,
        size: acacia_rhi::Extent3d,
        usage: TextureUsages,
    ) -> RhiResult<NativeTexture> {
        let texture = self.textures.lock().get_cloned(view.texture)?;
        if !texture.descriptor.usage.contains(usage) {
            return Err(RhiError::UsageMismatch {
                reason: "texture copy usage is missing".into(),
            });
        }
        validate_texture_range(&texture, view, size)?;
        Ok(texture)
    }
}

fn validate_range(total: u64, offset: u64, size: u64, operation: &'static str) -> RhiResult<()> {
    if size == 0 || offset.checked_add(size).is_none_or(|end| end > total) {
        Err(invalid(format!(
            "{operation} range is empty, overflowing, or out of bounds"
        )))
    } else {
        Ok(())
    }
}

fn ranges_overlap(
    first_offset: u64,
    first_size: u64,
    second_offset: u64,
    second_size: u64,
) -> bool {
    first_offset < second_offset.saturating_add(second_size)
        && second_offset < first_offset.saturating_add(first_size)
}

fn validate_query_resolve_offset(offset: u64) -> RhiResult<()> {
    if offset.is_multiple_of(wgpu::QUERY_RESOLVE_BUFFER_ALIGNMENT) {
        Ok(())
    } else {
        Err(invalid(format!(
            "query resolve offsets require {}-byte alignment",
            wgpu::QUERY_RESOLVE_BUFFER_ALIGNMENT
        )))
    }
}

pub(crate) fn require_usage<T>(actual: T, required: T, operation: &'static str) -> RhiResult<()>
where
    T: Copy + std::ops::BitAnd<Output = T> + PartialEq,
{
    if actual & required == required {
        Ok(())
    } else {
        Err(RhiError::UsageMismatch {
            reason: format!("{operation} lacks its required usage"),
        })
    }
}

pub(crate) fn invalid(reason: impl Into<String>) -> RhiError {
    RhiError::InvalidDescriptor {
        object: "compiled frame",
        reason: reason.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::{ranges_overlap, validate_query_resolve_offset, validate_range};

    #[test]
    fn packet_ranges_reject_empty_and_overflowing_regions() {
        assert!(validate_range(16, 0, 0, "test").is_err());
        assert!(validate_range(16, u64::MAX, 4, "test").is_err());
        assert!(validate_range(16, 4, 12, "test").is_ok());
    }

    #[test]
    fn overlap_check_distinguishes_adjacent_buffer_ranges() {
        assert!(ranges_overlap(0, 8, 4, 8));
        assert!(!ranges_overlap(0, 8, 8, 8));
    }

    #[test]
    fn query_resolve_offsets_require_256_byte_alignment() {
        assert!(validate_query_resolve_offset(0).is_ok());
        assert!(validate_query_resolve_offset(256).is_ok());
        assert!(validate_query_resolve_offset(8).is_err());
    }
}
