use std::{ptr, sync::Arc};

use acacia_rhi::{
    BufferUsages, CommandPosition, CommandSite, DirectWrite, Extent3d, MemoryIntent, RhiError, RhiResult,
    TextureAspect, TextureCopyView, TextureDimension, TextureFormat, TransferCommand, TransferPacket,
};
use objc2::{rc::Retained, runtime::ProtocolObject};
use objc2_foundation::{NSRange, NSString};
use objc2_metal::{
    MTLBlitCommandEncoder, MTLBlitOption, MTLBuffer, MTLCommandBuffer, MTLCommandEncoder, MTLDevice, MTLOrigin,
    MTLResourceOptions, MTLSize,
};

use super::{
    device::MetalDevice,
    resources::{MetalBuffer, NativeBuffer, NativeQueryStorage},
    timestamps::TimestampOrdering,
    transfer_layout::*,
};

const STAGING_ALIGNMENT: usize = acacia_rhi::COPY_BUFFER_ALIGNMENT as usize;
const MAX_REUSABLE_STAGING_BUFFERS: usize = 16;
const MAX_REUSABLE_STAGING_BUFFER_SIZE: u64 = 16 * 1024 * 1024;

impl MetalDevice {
    /// Encodes the transfer packet at `operation`, leaving out the writes in `direct`.
    pub(crate) fn encode_transfer(
        &self,
        command_buffer: &ProtocolObject<dyn MTLCommandBuffer>,
        packet: &TransferPacket,
        operation: usize,
        direct: &[DirectWrite<'_>],
        staging: &mut Vec<NativeBuffer>,
        timestamp_ordering: &mut TimestampOrdering,
    ) -> RhiResult<()> {
        // The host applies these writes itself, so they encode nothing and take no staging.
        let commands: Vec<_> = packet
            .commands
            .iter()
            .enumerate()
            .filter(|(command, _)| {
                let position = CommandPosition {
                    operation,
                    site: CommandSite::Command(*command),
                };
                !direct.iter().any(|write| write.position == position)
            })
            .map(|(_, command)| command)
            .collect();
        let packed_buffer_size = packed_buffer_upload_size(commands.iter().copied())?;
        let packed_buffer = (packed_buffer_size != 0)
            .then(|| self.acquire_staging_buffer(packed_buffer_size, "RHI packed write-buffer staging"))
            .transpose()?;
        let mut packed_buffer_offset = 0;
        let mut encoder: Option<Retained<ProtocolObject<dyn MTLBlitCommandEncoder>>> = None;
        for command in commands {
            if let TransferCommand::WriteTimestamp { query_set, query_index } = command
                && self.stage_timestamps()
            {
                if let Some(encoder) = encoder.take() {
                    encoder.endEncoding();
                }
                timestamp_ordering.before_sampling(&self.native, command_buffer)?;
                self.encode_stage_timestamp(command_buffer, *query_set, *query_index)?;
                continue;
            }
            if let TransferCommand::ResolveQuerySet { query_set, .. } = command
                && self.stage_timestamps()
                && self.query_sets.lock().get(*query_set)?.descriptor.ty == acacia_rhi::QueryType::Timestamp
            {
                if let Some(encoder) = encoder.take() {
                    encoder.endEncoding();
                }
                timestamp_ordering.before_resolve(&self.native, command_buffer)?;
            }
            if encoder.is_none() {
                let next = command_buffer
                    .blitCommandEncoder()
                    .ok_or_else(|| RhiError::DeviceLost {
                        reason: "Metal could not create a blit encoder".to_string(),
                    })?;
                if let Some(label) = packet.label.as_deref() {
                    next.setLabel(Some(&NSString::from_str(label)));
                }
                encoder = Some(next);
            }
            self.encode_transfer_command(
                encoder.as_ref().expect("the transfer encoder was created"),
                command,
                packed_buffer.as_ref(),
                &mut packed_buffer_offset,
                staging,
            )?;
            if self.stage_timestamps() {
                timestamp_ordering.mark_ordinary_work();
            }
        }
        if let Some(encoder) = encoder {
            encoder.endEncoding();
        }
        if let Some(packed_buffer) = packed_buffer {
            staging.push(packed_buffer);
        }
        Ok(())
    }

    /// Encodes one already-validated transfer command.
    ///
    /// `OrderedSubmission::validate` has proved every handle, usage, alignment
    /// and range before this runs, so the work here is native translation.
    fn encode_transfer_command(
        &self,
        encoder: &ProtocolObject<dyn MTLBlitCommandEncoder>,
        command: &TransferCommand,
        packed_buffer: Option<&NativeBuffer>,
        packed_buffer_offset: &mut usize,
        staging: &mut Vec<NativeBuffer>,
    ) -> RhiResult<()> {
        match command {
            TransferCommand::WriteBuffer { buffer, offset, data } => {
                let destination = self.buffers.lock().get(*buffer)?.clone();
                if !data.is_empty() {
                    self.transfers.staged_buffer_write(data.len() as u64);
                    let source = packed_buffer.expect("non-empty writes reserve packed staging");
                    let source_offset = align_staging_offset(*packed_buffer_offset)?;
                    let end = source_offset
                        .checked_add(data.len())
                        .ok_or_else(|| RhiError::ResourceExhausted {
                            reason: "Metal packed staging offset overflowed".to_string(),
                        })?;
                    let staged = source
                        .value
                        .bytes(source_offset..end)
                        .ok_or_else(|| RhiError::ResourceExhausted {
                            reason: "Metal packed staging is shorter than its writes".to_string(),
                        })?;
                    // SAFETY: the bytes lie inside the packed staging buffer and are as long as
                    // the data; no command reads that buffer until this submission is committed,
                    // and each write takes its own aligned range of it.
                    unsafe {
                        ptr::copy_nonoverlapping(data.as_ptr(), staged.as_ptr().cast::<u8>(), data.len());
                    }
                    // SAFETY: validation proved the destination range, and the staged range was
                    // checked against the packed buffer above.
                    unsafe {
                        encoder.copyFromBuffer_sourceOffset_toBuffer_destinationOffset_size(
                            source.value.argument(),
                            source_offset,
                            destination.value.argument(),
                            *offset as usize,
                            data.len(),
                        );
                    }
                    *packed_buffer_offset = end;
                }
            }
            TransferCommand::WriteTexture {
                destination,
                layout,
                size,
                data,
            } => {
                let texture = self.textures.lock().get(destination.texture)?.clone();
                let copy = texture_copy_layout(&texture.descriptor, *destination, *layout, *size)?;
                let staged = stage_texture_upload(data.len(), copy)?;
                let source = self.make_staging_buffer(staged.len, "RHI write-texture staging", |staging| {
                    staged.write(data, staging)
                })?;
                self.transfers.staged_texture_write(data.len() as u64);
                encode_buffer_to_texture(encoder, source.value.argument(), &texture, staged.copy)?;
                staging.push(source);
            }
            TransferCommand::CopyBufferToBuffer {
                source,
                source_offset,
                destination,
                destination_offset,
                size,
            } => {
                let source = self.buffers.lock().get(*source)?.clone();
                let destination = self.buffers.lock().get(*destination)?.clone();
                // SAFETY: core validation proved both ranges and their alignment against their
                // buffers.
                unsafe {
                    encoder.copyFromBuffer_sourceOffset_toBuffer_destinationOffset_size(
                        source.value.argument(),
                        *source_offset as usize,
                        destination.value.argument(),
                        *destination_offset as usize,
                        *size as usize,
                    );
                }
            }
            TransferCommand::CopyBufferToTexture {
                source,
                destination,
                size,
            } => {
                let buffer = self.buffers.lock().get(source.buffer)?.clone();
                let texture = self.textures.lock().get(destination.texture)?.clone();
                let copy = texture_copy_layout(&texture.descriptor, *destination, source.layout, *size)?;
                encode_buffer_to_texture(encoder, buffer.value.argument(), &texture, copy)?;
            }
            TransferCommand::CopyTextureToBuffer {
                source,
                destination,
                size,
            } => {
                let texture = self.textures.lock().get(source.texture)?.clone();
                let buffer = self.buffers.lock().get(destination.buffer)?.clone();
                let copy = texture_copy_layout(&texture.descriptor, *source, destination.layout, *size)?;
                encode_texture_to_buffer(encoder, &texture, buffer.value.argument(), copy)?;
            }
            TransferCommand::CopyTextureToTexture {
                source,
                destination,
                size,
            } => {
                let source_texture = self.textures.lock().get(source.texture)?.clone();
                let destination_texture = self.textures.lock().get(destination.texture)?.clone();
                let encoded = texture_to_texture_extent(
                    &source_texture.descriptor,
                    *source,
                    &destination_texture.descriptor,
                    *destination,
                    *size,
                );
                encode_texture_to_texture(
                    encoder,
                    &source_texture,
                    *source,
                    &destination_texture,
                    *destination,
                    encoded,
                );
            }
            TransferCommand::ClearBuffer { buffer, offset, size } => {
                let buffer = self.buffers.lock().get(*buffer)?.clone();
                let size = size.unwrap_or(buffer.descriptor.size.saturating_sub(*offset));
                encoder.fillBuffer_range_value(
                    buffer.value.argument(),
                    NSRange::new(*offset as usize, size as usize),
                    0,
                );
            }
            TransferCommand::ResolveQuerySet {
                query_set,
                first_query,
                query_count,
                destination,
                destination_offset,
            } => {
                let query = self.query_sets.lock().get(*query_set)?.clone();
                let destination = self.buffers.lock().get(*destination)?.clone();
                let bytes = u64::from(*query_count) * 8;
                if *query_count == 0 {
                    return Err(RhiError::InvalidDescriptor {
                        object: "query resolve",
                        reason: acacia_rhi::DescriptorValidationError::ZeroQueryCount,
                    });
                }
                if first_query
                    .checked_add(*query_count)
                    .is_none_or(|end| end > query.descriptor.count)
                {
                    return Err(RhiError::InvalidDescriptor {
                        object: "query resolve",
                        reason: acacia_rhi::DescriptorValidationError::QueryRangeOutOfBounds {
                            start: *first_query,
                            end: first_query.saturating_add(*query_count),
                            count: query.descriptor.count,
                        },
                    });
                }
                if !destination_offset.is_multiple_of(acacia_rhi::QUERY_RESOLVE_BUFFER_ALIGNMENT) {
                    return Err(RhiError::InvalidDescriptor {
                        object: "query resolve",
                        reason: acacia_rhi::DescriptorValidationError::QueryResolveOffsetMisaligned {
                            offset: *destination_offset,
                            alignment: acacia_rhi::QUERY_RESOLVE_BUFFER_ALIGNMENT,
                        },
                    });
                }
                if destination_offset
                    .checked_add(bytes)
                    .is_none_or(|end| end > destination.descriptor.size)
                {
                    return Err(RhiError::InvalidDescriptor {
                        object: "query resolve",
                        reason: acacia_rhi::DescriptorValidationError::QueryResolveDestinationOutOfBounds {
                            offset: *destination_offset,
                            size: bytes,
                            buffer_size: destination.descriptor.size,
                        },
                    });
                }
                if !destination.descriptor.usage.contains(BufferUsages::QUERY_RESOLVE) {
                    return Err(RhiError::InvalidDescriptor {
                        object: "query resolve",
                        reason: acacia_rhi::DescriptorValidationError::QueryResolveMissingUsage {
                            usage: destination.descriptor.usage,
                        },
                    });
                }
                // SAFETY: the guard above bounded the nonempty query range,
                // destination span and resolve alignment. Native clones retain the
                // same-device resources, and ordinary command buffers retain them in flight.
                unsafe {
                    match &query.storage {
                        NativeQueryStorage::Occlusion(buffer) => encoder
                            .copyFromBuffer_sourceOffset_toBuffer_destinationOffset_size(
                                buffer.value.argument(),
                                *first_query as usize * 8,
                                destination.value.argument(),
                                *destination_offset as usize,
                                u64::from(*query_count) as usize * 8,
                            ),
                        NativeQueryStorage::Timestamp(samples) => encoder
                            .resolveCounters_inRange_destinationBuffer_destinationOffset(
                                &samples.buffer,
                                NSRange::new(*first_query as usize, *query_count as usize),
                                destination.value.argument(),
                                *destination_offset as usize,
                            ),
                    }
                }
            }
            TransferCommand::WriteTimestamp { query_set, query_index } => {
                self.encode_blit_timestamp(encoder, *query_set, *query_index)?;
            }
        }
        Ok(())
    }

    /// A staging buffer of `len` bytes that `fill` writes straight into the
    /// shared memory Metal blits from.
    fn make_staging_buffer(&self, len: usize, label: &str, fill: impl FnOnce(&mut [u8])) -> RhiResult<NativeBuffer> {
        if len == 0 {
            return Err(RhiError::InvalidDescriptor {
                object: "staging buffer",
                reason: acacia_rhi::DescriptorValidationError::ZeroStagingBufferSize,
            });
        }
        let buffer = self.acquire_staging_buffer(len, label)?;
        let mut contents = buffer.value.bytes(0..len).ok_or_else(|| RhiError::ResourceExhausted {
            reason: format!("Metal staging holds fewer than {len} bytes"),
        })?;
        // SAFETY: the bytes lie inside the staging buffer, which no command reads until the
        // caller encodes a blit from it, and nothing else holds a reference into it.
        fill(unsafe { contents.as_mut() });
        Ok(buffer)
    }

    fn acquire_staging_buffer(&self, size: usize, label: &str) -> RhiResult<NativeBuffer> {
        let size = u64::try_from(size).map_err(|_| RhiError::ResourceExhausted {
            reason: "Metal staging size does not fit u64".to_string(),
        })?;
        let reused = {
            let mut pool = self.staging_pool.lock();
            let candidate = pool
                .iter()
                .enumerate()
                .filter(|(_, buffer)| buffer.descriptor.size >= size)
                .min_by_key(|(_, buffer)| buffer.descriptor.size)
                .map(|(index, _)| index);
            candidate.map(|index| pool.swap_remove(index))
        };

        let mut buffer = if let Some(buffer) = reused {
            buffer
        } else {
            let value = self
                .native
                .newBufferWithLength_options(size as usize, MTLResourceOptions::StorageModeShared)
                .ok_or_else(|| RhiError::ResourceExhausted {
                    reason: format!("Metal could not allocate {size} staging bytes"),
                })?;
            self.transfers.staging_allocation(size);
            NativeBuffer {
                value: MetalBuffer::new(value, None),
                descriptor: Arc::new(acacia_rhi::BufferDescriptor {
                    label: Some(label.to_string()),
                    size,
                    usage: BufferUsages::COPY_SRC,
                    memory: MemoryIntent::CpuWriteOften,
                }),
                last_submission: None,
            }
        };
        buffer.value.set_label(label);
        buffer.descriptor = Arc::new(acacia_rhi::BufferDescriptor {
            label: Some(label.to_string()),
            size: buffer.descriptor.size,
            usage: BufferUsages::COPY_SRC,
            memory: MemoryIntent::CpuWriteOften,
        });
        Ok(buffer)
    }

    pub(crate) fn recycle_staging_buffers(&self, buffers: Vec<NativeBuffer>) {
        let mut pool = self.staging_pool.lock();
        for buffer in buffers {
            if pool.len() == MAX_REUSABLE_STAGING_BUFFERS {
                break;
            }
            if buffer.descriptor.size <= MAX_REUSABLE_STAGING_BUFFER_SIZE {
                pool.push(buffer);
            }
        }
    }
}

fn packed_buffer_upload_size<'a>(commands: impl IntoIterator<Item = &'a TransferCommand<'a>>) -> RhiResult<usize> {
    let mut size = 0_usize;
    for command in commands {
        let TransferCommand::WriteBuffer { data, .. } = command else {
            continue;
        };
        if data.is_empty() {
            continue;
        }
        size = align_staging_offset(size)?;
        size = size
            .checked_add(data.len())
            .ok_or_else(|| RhiError::ResourceExhausted {
                reason: "Metal packed staging size overflowed".to_string(),
            })?;
    }
    Ok(size)
}

fn align_staging_offset(offset: usize) -> RhiResult<usize> {
    offset
        .checked_add(STAGING_ALIGNMENT - 1)
        .map(|value| value / STAGING_ALIGNMENT * STAGING_ALIGNMENT)
        .ok_or_else(|| RhiError::ResourceExhausted {
            reason: "Metal packed staging alignment overflowed".to_string(),
        })
}

fn encode_buffer_to_texture(
    encoder: &ProtocolObject<dyn MTLBlitCommandEncoder>,
    buffer: &ProtocolObject<dyn MTLBuffer>,
    texture: &super::resources::NativeTexture,
    copy: TextureBufferCopy,
) -> RhiResult<()> {
    let options = blit_option(texture.descriptor.format, copy.aspect);
    if copy.dimension == TextureDimension::D3 {
        // SAFETY: texture_copy_layout and core validation bounded the copy against the texture's
        // subresource and the buffer's length.
        unsafe {
            encoder.copyFromBuffer_sourceOffset_sourceBytesPerRow_sourceBytesPerImage_sourceSize_toTexture_destinationSlice_destinationLevel_destinationOrigin_options(buffer, copy.layout.offset as usize, copy.bytes_per_row as usize, copy.bytes_per_image as usize, mtl_size(copy.size), texture.value.argument(), 0, copy.mip_level as usize, mtl_origin(copy.origin), options);
        }
    } else {
        for layer in 0..copy.size.depth_or_array_layers {
            let offset = copy.layout.offset + u64::from(layer) * copy.bytes_per_image;
            let size = MTLSize {
                width: copy.size.width as usize,
                height: copy.size.height as usize,
                depth: 1,
            };
            let origin = MTLOrigin {
                x: copy.origin.x as usize,
                y: copy.origin.y as usize,
                z: 0,
            };
            // SAFETY: texture_copy_layout and core validation bounded the copy against the
            // texture's subresource and the buffer's length.
            unsafe {
                encoder.copyFromBuffer_sourceOffset_sourceBytesPerRow_sourceBytesPerImage_sourceSize_toTexture_destinationSlice_destinationLevel_destinationOrigin_options(buffer, offset as usize, copy.bytes_per_row as usize, copy.bytes_per_image as usize, size, texture.value.argument(), (copy.origin.z + layer) as usize, copy.mip_level as usize, origin, options);
            }
        }
    }
    Ok(())
}

fn encode_texture_to_buffer(
    encoder: &ProtocolObject<dyn MTLBlitCommandEncoder>,
    texture: &super::resources::NativeTexture,
    buffer: &ProtocolObject<dyn MTLBuffer>,
    copy: TextureBufferCopy,
) -> RhiResult<()> {
    let options = blit_option(texture.descriptor.format, copy.aspect);
    if copy.dimension == TextureDimension::D3 {
        // SAFETY: texture_copy_layout and core validation bounded the copy against the texture's
        // subresource and the buffer's length.
        unsafe {
            encoder.copyFromTexture_sourceSlice_sourceLevel_sourceOrigin_sourceSize_toBuffer_destinationOffset_destinationBytesPerRow_destinationBytesPerImage_options(texture.value.argument(), 0, copy.mip_level as usize, mtl_origin(copy.origin), mtl_size(copy.size), buffer, copy.layout.offset as usize, copy.bytes_per_row as usize, copy.bytes_per_image as usize, options);
        }
    } else {
        for layer in 0..copy.size.depth_or_array_layers {
            let offset = copy.layout.offset + u64::from(layer) * copy.bytes_per_image;
            // SAFETY: texture_copy_layout and core validation bounded the copy against the
            // texture's subresource and the buffer's length.
            unsafe {
                encoder.copyFromTexture_sourceSlice_sourceLevel_sourceOrigin_sourceSize_toBuffer_destinationOffset_destinationBytesPerRow_destinationBytesPerImage_options(texture.value.argument(), (copy.origin.z + layer) as usize, copy.mip_level as usize, MTLOrigin { x: copy.origin.x as usize, y: copy.origin.y as usize, z: 0 }, MTLSize { width: copy.size.width as usize, height: copy.size.height as usize, depth: 1 }, buffer, offset as usize, copy.bytes_per_row as usize, copy.bytes_per_image as usize, options);
            }
        }
    }
    Ok(())
}

fn encode_texture_to_texture(
    encoder: &ProtocolObject<dyn MTLBlitCommandEncoder>,
    source: &super::resources::NativeTexture,
    source_view: TextureCopyView,
    destination: &super::resources::NativeTexture,
    destination_view: TextureCopyView,
    size: Extent3d,
) {
    if source.descriptor.dimension == TextureDimension::D3 {
        // SAFETY: core validation bounded both regions against their textures, and
        // texture_to_texture_extent clamped the size to their logical texels.
        unsafe {
            encoder.copyFromTexture_sourceSlice_sourceLevel_sourceOrigin_sourceSize_toTexture_destinationSlice_destinationLevel_destinationOrigin(source.value.argument(), 0, source_view.mip_level as usize, mtl_origin(source_view.origin), mtl_size(size), destination.value.argument(), 0, destination_view.mip_level as usize, mtl_origin(destination_view.origin));
        }
    } else {
        for layer in 0..size.depth_or_array_layers {
            // SAFETY: core validation bounded both regions against their textures, and
            // texture_to_texture_extent clamped the size to their logical texels.
            unsafe {
                encoder.copyFromTexture_sourceSlice_sourceLevel_sourceOrigin_sourceSize_toTexture_destinationSlice_destinationLevel_destinationOrigin(source.value.argument(), (source_view.origin.z + layer) as usize, source_view.mip_level as usize, MTLOrigin { x: source_view.origin.x as usize, y: source_view.origin.y as usize, z: 0 }, MTLSize { width: size.width as usize, height: size.height as usize, depth: 1 }, destination.value.argument(), (destination_view.origin.z + layer) as usize, destination_view.mip_level as usize, MTLOrigin { x: destination_view.origin.x as usize, y: destination_view.origin.y as usize, z: 0 });
            }
        }
    }
}

/// The extent Metal's blit encoder must actually be handed.
///
/// The portable contract addresses padded blocks, and both sides of the copy
/// were bounded against that padded extent during validation. Metal wants the
/// logical texels, so each side is clamped and the smaller region wins.
fn texture_to_texture_extent(
    source: &acacia_rhi::TextureDescriptor,
    source_view: TextureCopyView,
    destination: &acacia_rhi::TextureDescriptor,
    destination_view: TextureCopyView,
    size: Extent3d,
) -> Extent3d {
    let source_extent = logical_copy_extent(source, source_view, size);
    let destination_extent = logical_copy_extent(destination, destination_view, size);
    Extent3d {
        width: source_extent.width.min(destination_extent.width),
        height: source_extent.height.min(destination_extent.height),
        depth_or_array_layers: source_extent
            .depth_or_array_layers
            .min(destination_extent.depth_or_array_layers),
    }
}

fn logical_copy_extent(descriptor: &acacia_rhi::TextureDescriptor, view: TextureCopyView, size: Extent3d) -> Extent3d {
    let width = (descriptor.size.width >> view.mip_level).max(1);
    let height = (descriptor.size.height >> view.mip_level).max(1);
    Extent3d {
        width: size.width.min(width.saturating_sub(view.origin.x).max(1)),
        height: size.height.min(height.saturating_sub(view.origin.y).max(1)),
        depth_or_array_layers: size.depth_or_array_layers,
    }
}

fn blit_option(format: TextureFormat, aspect: TextureAspect) -> MTLBlitOption {
    match (format, aspect) {
        (TextureFormat::Depth24PlusStencil8 | TextureFormat::Depth32FloatStencil8, TextureAspect::DepthOnly) => {
            MTLBlitOption::DepthFromDepthStencil
        }
        (TextureFormat::Depth24PlusStencil8 | TextureFormat::Depth32FloatStencil8, TextureAspect::StencilOnly) => {
            MTLBlitOption::StencilFromDepthStencil
        }
        _ => MTLBlitOption::None,
    }
}
fn mtl_origin(value: acacia_rhi::Origin3d) -> MTLOrigin {
    MTLOrigin {
        x: value.x as usize,
        y: value.y as usize,
        z: value.z as usize,
    }
}
fn mtl_size(value: Extent3d) -> MTLSize {
    MTLSize {
        width: value.width as usize,
        height: value.height as usize,
        depth: value.depth_or_array_layers as usize,
    }
}

#[cfg(test)]
#[path = "../tests/macos/transfer/mod.rs"]
mod tests;
