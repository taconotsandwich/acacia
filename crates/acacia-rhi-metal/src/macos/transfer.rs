use std::{ptr, sync::Arc};

use acacia_rhi::{
    validation::{buffer_copy_ranges_overlap, texture_copy_regions_overlap},
    BufferUsages, Extent3d, MemoryIntent, QueryType, RhiError, RhiResult, TextureAspect,
    TextureCopySide, TextureCopyView, TextureDimension, TextureFormat, TextureUsages,
    TransferCommand, TransferPacket, COPY_BUFFER_ALIGNMENT, QUERY_RESOLVE_BUFFER_ALIGNMENT,
};
use objc2::runtime::ProtocolObject;
use objc2_foundation::{NSRange, NSString};
use objc2_metal::{
    MTLBlitCommandEncoder, MTLBlitOption, MTLBuffer, MTLCommandBuffer, MTLCommandEncoder,
    MTLDevice, MTLOrigin, MTLResource, MTLResourceOptions, MTLSize,
};

use super::{
    device::MetalDevice, resource_validation::aspect_is_compatible, resources::NativeBuffer,
    transfer_formats::*, transfer_layout::*,
};

impl MetalDevice {
    pub(crate) fn encode_transfer(
        &self,
        command_buffer: &ProtocolObject<dyn MTLCommandBuffer>,
        packet: &TransferPacket,
        operation: usize,
        staging: &mut Vec<NativeBuffer>,
    ) -> RhiResult<()> {
        let encoder = command_buffer
            .blitCommandEncoder()
            .ok_or_else(|| RhiError::DeviceLost {
                reason: "Metal could not create a blit encoder".to_string(),
            })?;
        if let Some(label) = packet.label.as_deref() {
            encoder.setLabel(Some(&NSString::from_str(label)));
        }
        for (command_index, command) in packet.commands.iter().enumerate() {
            self.encode_transfer_command(&encoder, command, operation, command_index, staging)?;
        }
        encoder.endEncoding();
        Ok(())
    }

    fn encode_transfer_command(
        &self,
        encoder: &ProtocolObject<dyn MTLBlitCommandEncoder>,
        command: &TransferCommand,
        operation: usize,
        command_index: usize,
        staging: &mut Vec<NativeBuffer>,
    ) -> RhiResult<()> {
        match command {
            TransferCommand::WriteBuffer {
                buffer,
                offset,
                data,
            } => {
                let destination = self.buffers.lock().get(*buffer)?.clone();
                require_buffer_usage(&destination, BufferUsages::COPY_DST, "write buffer")?;
                require_buffer_range(&destination, *offset, data.len() as u64)?;
                if !data.is_empty() {
                    let source = self.make_staging_buffer(data, "RHI write-buffer staging")?;
                    unsafe {
                        encoder.copyFromBuffer_sourceOffset_toBuffer_destinationOffset_size(
                            &source.value,
                            0,
                            &destination.value,
                            *offset as usize,
                            data.len(),
                        );
                    }
                    staging.push(source);
                }
            }
            TransferCommand::WriteTexture {
                destination,
                layout,
                size,
                data,
            } => {
                let texture = self.textures.lock().get(destination.texture)?.clone();
                require_texture_usage(&texture, TextureUsages::COPY_DST, "write texture")?;
                let copy = texture_copy_layout(
                    &texture.descriptor,
                    *destination,
                    *layout,
                    *size,
                    data.len() as u64,
                    false,
                    TextureCopySide::Destination,
                )?;
                let (upload, copy) = repack_texture_upload(data, copy)?;
                let source = self.make_staging_buffer(&upload, "RHI write-texture staging")?;
                encode_buffer_to_texture(encoder, &source.value, &texture, copy)?;
                staging.push(source);
            }
            TransferCommand::CopyBufferToBuffer {
                source,
                source_offset,
                destination,
                destination_offset,
                size,
            } => {
                if source == destination
                    && buffer_copy_ranges_overlap(*source_offset, *destination_offset, *size)
                {
                    return Err(invalid(
                        operation,
                        command_index,
                        "source and destination buffer copy ranges overlap",
                    ));
                }
                let source = self.buffers.lock().get(*source)?.clone();
                let destination = self.buffers.lock().get(*destination)?.clone();
                require_buffer_usage(&source, BufferUsages::COPY_SRC, "buffer copy source")?;
                require_buffer_usage(
                    &destination,
                    BufferUsages::COPY_DST,
                    "buffer copy destination",
                )?;
                require_buffer_range(&source, *source_offset, *size)?;
                require_buffer_range(&destination, *destination_offset, *size)?;
                unsafe {
                    encoder.copyFromBuffer_sourceOffset_toBuffer_destinationOffset_size(
                        &source.value,
                        *source_offset as usize,
                        &destination.value,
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
                require_buffer_usage(&buffer, BufferUsages::COPY_SRC, "texture copy source")?;
                require_texture_usage(
                    &texture,
                    TextureUsages::COPY_DST,
                    "texture copy destination",
                )?;
                let copy = texture_copy_layout(
                    &texture.descriptor,
                    *destination,
                    source.layout,
                    *size,
                    buffer.descriptor.size,
                    true,
                    TextureCopySide::Destination,
                )?;
                require_buffer_copy_range(&buffer, copy)?;
                encode_buffer_to_texture(encoder, &buffer.value, &texture, copy)?;
            }
            TransferCommand::CopyTextureToBuffer {
                source,
                destination,
                size,
            } => {
                let texture = self.textures.lock().get(source.texture)?.clone();
                let buffer = self.buffers.lock().get(destination.buffer)?.clone();
                require_texture_usage(&texture, TextureUsages::COPY_SRC, "texture copy source")?;
                require_buffer_usage(&buffer, BufferUsages::COPY_DST, "texture copy destination")?;
                let copy = texture_copy_layout(
                    &texture.descriptor,
                    *source,
                    destination.layout,
                    *size,
                    buffer.descriptor.size,
                    true,
                    TextureCopySide::Source,
                )?;
                require_buffer_copy_range(&buffer, copy)?;
                encode_texture_to_buffer(encoder, &texture, &buffer.value, copy)?;
            }
            TransferCommand::CopyTextureToTexture {
                source,
                destination,
                size,
            } => {
                let source_texture = self.textures.lock().get(source.texture)?.clone();
                let destination_texture = self.textures.lock().get(destination.texture)?.clone();
                require_texture_usage(
                    &source_texture,
                    TextureUsages::COPY_SRC,
                    "texture copy source",
                )?;
                require_texture_usage(
                    &destination_texture,
                    TextureUsages::COPY_DST,
                    "texture copy destination",
                )?;
                let encoded = validate_texture_to_texture(
                    &source_texture,
                    *source,
                    &destination_texture,
                    *destination,
                    *size,
                )?;
                encode_texture_to_texture(
                    encoder,
                    &source_texture,
                    *source,
                    &destination_texture,
                    *destination,
                    encoded,
                );
            }
            TransferCommand::ClearBuffer {
                buffer,
                offset,
                size,
            } => {
                let buffer = self.buffers.lock().get(*buffer)?.clone();
                require_buffer_usage(&buffer, BufferUsages::COPY_DST, "clear buffer")?;
                let size = size.unwrap_or(buffer.descriptor.size.saturating_sub(*offset));
                if size == 0 || !size.is_multiple_of(COPY_BUFFER_ALIGNMENT) {
                    return Err(invalid(
                        operation,
                        command_index,
                        "clear length is empty or not four-byte aligned",
                    ));
                }
                require_buffer_range(&buffer, *offset, size)?;
                encoder.fillBuffer_range_value(
                    &buffer.value,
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
                if query.descriptor.ty != QueryType::Occlusion
                    || first_query
                        .checked_add(*query_count)
                        .is_none_or(|end| end > query.descriptor.count)
                {
                    return Err(invalid(
                        operation,
                        command_index,
                        "query range is out of bounds",
                    ));
                }
                if !destination_offset.is_multiple_of(QUERY_RESOLVE_BUFFER_ALIGNMENT) {
                    return Err(invalid(
                        operation,
                        command_index,
                        "query resolve offsets require 256-byte alignment",
                    ));
                }
                let destination = self.buffers.lock().get(*destination)?.clone();
                require_buffer_usage(
                    &destination,
                    BufferUsages::QUERY_RESOLVE,
                    "query resolve destination",
                )?;
                let size = u64::from(*query_count) * 8;
                require_buffer_range(&destination, *destination_offset, size)?;
                unsafe {
                    encoder.copyFromBuffer_sourceOffset_toBuffer_destinationOffset_size(
                        &query.buffer.value,
                        *first_query as usize * 8,
                        &destination.value,
                        *destination_offset as usize,
                        size as usize,
                    );
                }
            }
            TransferCommand::WriteTimestamp { .. } => {
                return Err(RhiError::Unsupported {
                    operation: "Metal timestamp writes are not advertised",
                });
            }
        }
        Ok(())
    }

    pub(crate) fn make_staging_buffer(&self, data: &[u8], label: &str) -> RhiResult<NativeBuffer> {
        if data.is_empty() {
            return Err(RhiError::InvalidDescriptor {
                object: "staging buffer",
                reason: "staging data must not be empty".to_string(),
            });
        }
        let value = self
            .native
            .newBufferWithLength_options(data.len(), MTLResourceOptions::StorageModeShared)
            .ok_or_else(|| RhiError::ResourceExhausted {
                reason: format!("Metal could not allocate {} staging bytes", data.len()),
            })?;
        unsafe {
            ptr::copy_nonoverlapping(
                data.as_ptr(),
                value.contents().as_ptr().cast::<u8>(),
                data.len(),
            );
        }
        value.setLabel(Some(&NSString::from_str(label)));
        Ok(NativeBuffer {
            value,
            descriptor: Arc::new(acacia_rhi::BufferDescriptor {
                label: Some(label.to_string()),
                size: data.len() as u64,
                usage: BufferUsages::COPY_SRC,
                memory: MemoryIntent::CpuWriteOnce,
            }),
        })
    }
}

fn encode_buffer_to_texture(
    encoder: &ProtocolObject<dyn MTLBlitCommandEncoder>,
    buffer: &ProtocolObject<dyn MTLBuffer>,
    texture: &super::resources::NativeTexture,
    copy: TextureBufferCopy,
) -> RhiResult<()> {
    let options = blit_option(texture.descriptor.format, copy.aspect);
    if copy.dimension == TextureDimension::D3 {
        unsafe {
            encoder.copyFromBuffer_sourceOffset_sourceBytesPerRow_sourceBytesPerImage_sourceSize_toTexture_destinationSlice_destinationLevel_destinationOrigin_options(buffer, copy.layout.offset as usize, copy.bytes_per_row as usize, copy.bytes_per_image as usize, mtl_size(copy.size), &texture.value, 0, copy.mip_level as usize, mtl_origin(copy.origin), options);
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
            unsafe {
                encoder.copyFromBuffer_sourceOffset_sourceBytesPerRow_sourceBytesPerImage_sourceSize_toTexture_destinationSlice_destinationLevel_destinationOrigin_options(buffer, offset as usize, copy.bytes_per_row as usize, copy.bytes_per_image as usize, size, &texture.value, (copy.origin.z + layer) as usize, copy.mip_level as usize, origin, options);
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
        unsafe {
            encoder.copyFromTexture_sourceSlice_sourceLevel_sourceOrigin_sourceSize_toBuffer_destinationOffset_destinationBytesPerRow_destinationBytesPerImage_options(&texture.value, 0, copy.mip_level as usize, mtl_origin(copy.origin), mtl_size(copy.size), buffer, copy.layout.offset as usize, copy.bytes_per_row as usize, copy.bytes_per_image as usize, options);
        }
    } else {
        for layer in 0..copy.size.depth_or_array_layers {
            let offset = copy.layout.offset + u64::from(layer) * copy.bytes_per_image;
            unsafe {
                encoder.copyFromTexture_sourceSlice_sourceLevel_sourceOrigin_sourceSize_toBuffer_destinationOffset_destinationBytesPerRow_destinationBytesPerImage_options(&texture.value, (copy.origin.z + layer) as usize, copy.mip_level as usize, MTLOrigin { x: copy.origin.x as usize, y: copy.origin.y as usize, z: 0 }, MTLSize { width: copy.size.width as usize, height: copy.size.height as usize, depth: 1 }, buffer, offset as usize, copy.bytes_per_row as usize, copy.bytes_per_image as usize, options);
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
        unsafe {
            encoder.copyFromTexture_sourceSlice_sourceLevel_sourceOrigin_sourceSize_toTexture_destinationSlice_destinationLevel_destinationOrigin(&source.value, 0, source_view.mip_level as usize, mtl_origin(source_view.origin), mtl_size(size), &destination.value, 0, destination_view.mip_level as usize, mtl_origin(destination_view.origin));
        }
    } else {
        for layer in 0..size.depth_or_array_layers {
            unsafe {
                encoder.copyFromTexture_sourceSlice_sourceLevel_sourceOrigin_sourceSize_toTexture_destinationSlice_destinationLevel_destinationOrigin(&source.value, (source_view.origin.z + layer) as usize, source_view.mip_level as usize, MTLOrigin { x: source_view.origin.x as usize, y: source_view.origin.y as usize, z: 0 }, MTLSize { width: size.width as usize, height: size.height as usize, depth: 1 }, &destination.value, (destination_view.origin.z + layer) as usize, destination_view.mip_level as usize, MTLOrigin { x: destination_view.origin.x as usize, y: destination_view.origin.y as usize, z: 0 });
            }
        }
    }
}

/// Checks one side of a texture-to-texture copy and returns the extent Metal
/// must actually be handed.
///
/// Bounds are taken against the padded physical extent and every dimension must
/// be a whole number of blocks, which is what a portable copy means. Metal's
/// blit encoder then wants the *logical* extent, so the accepted region is
/// clamped down before encoding, exactly as the buffer-copy path already does.
fn validate_texture_copy_extent(
    descriptor: &acacia_rhi::TextureDescriptor,
    view: TextureCopyView,
    size: Extent3d,
) -> RhiResult<Extent3d> {
    if view.mip_level >= descriptor.mip_level_count {
        return Err(RhiError::InvalidDescriptor {
            object: "texture copy",
            reason: "mip level is out of bounds".to_string(),
        });
    }
    if !aspect_is_compatible(descriptor.format, view.aspect) {
        return Err(RhiError::InvalidDescriptor {
            object: "texture copy",
            reason: "copy aspect is unsupported".to_string(),
        });
    }
    if size.width == 0 || size.height == 0 || size.depth_or_array_layers == 0 {
        return Err(RhiError::InvalidDescriptor {
            object: "texture copy",
            reason: "texture copy extent is empty".to_string(),
        });
    }
    let width = (descriptor.size.width >> view.mip_level).max(1);
    let height = (descriptor.size.height >> view.mip_level).max(1);
    let depth = if descriptor.dimension == TextureDimension::D3 {
        (descriptor.size.depth_or_array_layers >> view.mip_level).max(1)
    } else {
        descriptor.size.depth_or_array_layers
    };
    let (block_width, block_height, _) = block_info(descriptor.format);
    let physical_width = width.div_ceil(block_width) * block_width;
    let physical_height = height.div_ceil(block_height) * block_height;
    if (descriptor.format.is_depth_stencil() || descriptor.sample_count > 1)
        && (view.origin.x != 0
            || view.origin.y != 0
            || size.width != physical_width
            || size.height != physical_height)
    {
        return Err(RhiError::InvalidDescriptor {
            object: "texture copy",
            reason: "depth/stencil and multisampled texture copies require the full mip width and height"
                .to_string(),
        });
    }
    if !view.origin.x.is_multiple_of(block_width)
        || !view.origin.y.is_multiple_of(block_height)
        || !size.width.is_multiple_of(block_width)
        || !size.height.is_multiple_of(block_height)
    {
        return Err(RhiError::InvalidDescriptor {
            object: "texture copy",
            reason: "copy origin or extent is not block-aligned".to_string(),
        });
    }
    if view
        .origin
        .x
        .checked_add(size.width)
        .is_none_or(|end| end > physical_width)
        || view
            .origin
            .y
            .checked_add(size.height)
            .is_none_or(|end| end > physical_height)
        || view
            .origin
            .z
            .checked_add(size.depth_or_array_layers)
            .is_none_or(|end| end > depth)
    {
        return Err(RhiError::InvalidDescriptor {
            object: "texture copy",
            reason: "copy extent is out of bounds".to_string(),
        });
    }
    Ok(Extent3d {
        width: size.width.min(width - view.origin.x),
        height: size.height.min(height - view.origin.y),
        depth_or_array_layers: size.depth_or_array_layers,
    })
}

fn validate_texture_to_texture(
    source: &super::resources::NativeTexture,
    source_view: TextureCopyView,
    destination: &super::resources::NativeTexture,
    destination_view: TextureCopyView,
    size: Extent3d,
) -> RhiResult<Extent3d> {
    let source_extent = validate_texture_copy_extent(&source.descriptor, source_view, size)?;
    let destination_extent =
        validate_texture_copy_extent(&destination.descriptor, destination_view, size)?;
    if !source
        .descriptor
        .format
        .is_copy_compatible_with(destination.descriptor.format)
        || source.descriptor.sample_count != destination.descriptor.sample_count
        || !source
            .descriptor
            .format
            .aspect_is_whole_format(source_view.aspect)
        || !destination
            .descriptor
            .format
            .aspect_is_whole_format(destination_view.aspect)
    {
        return Err(RhiError::InvalidDescriptor {
            object: "texture copy",
            reason: "texture-to-texture copies require equal formats/sample counts and all aspects"
                .to_string(),
        });
    }
    if source_view.texture == destination_view.texture
        && source_view.mip_level == destination_view.mip_level
        && texture_copy_regions_overlap(
            source.descriptor.dimension,
            source_view.origin,
            destination_view.origin,
            size,
        )
    {
        return Err(RhiError::InvalidDescriptor {
            object: "texture copy",
            reason: "source and destination texture subresources overlap".to_string(),
        });
    }
    Ok(Extent3d {
        width: source_extent.width.min(destination_extent.width),
        height: source_extent.height.min(destination_extent.height),
        depth_or_array_layers: source_extent
            .depth_or_array_layers
            .min(destination_extent.depth_or_array_layers),
    })
}

fn require_buffer_copy_range(buffer: &NativeBuffer, copy: TextureBufferCopy) -> RhiResult<()> {
    if copy.required_end <= buffer.descriptor.size {
        Ok(())
    } else {
        Err(RhiError::InvalidDescriptor {
            object: "texture copy",
            reason: "buffer range is out of bounds".to_string(),
        })
    }
}
fn require_buffer_range(buffer: &NativeBuffer, offset: u64, size: u64) -> RhiResult<()> {
    if offset
        .checked_add(size)
        .is_some_and(|end| end <= buffer.descriptor.size)
    {
        Ok(())
    } else {
        Err(RhiError::InvalidDescriptor {
            object: "buffer operation",
            reason: "buffer range is out of bounds".to_string(),
        })
    }
}
fn require_buffer_usage(
    buffer: &NativeBuffer,
    usage: BufferUsages,
    operation: &'static str,
) -> RhiResult<()> {
    if buffer.descriptor.usage.contains(usage) {
        Ok(())
    } else {
        Err(RhiError::UsageMismatch {
            reason: format!("{operation} requires {usage:?}"),
        })
    }
}
fn require_texture_usage(
    texture: &super::resources::NativeTexture,
    usage: TextureUsages,
    operation: &'static str,
) -> RhiResult<()> {
    if texture.descriptor.usage.contains(usage) {
        Ok(())
    } else {
        Err(RhiError::UsageMismatch {
            reason: format!("{operation} requires {usage:?}"),
        })
    }
}
fn invalid(operation: usize, command: usize, reason: impl Into<String>) -> RhiError {
    RhiError::InvalidCommand {
        operation,
        command: Some(command),
        reason: reason.into(),
    }
}
fn blit_option(format: TextureFormat, aspect: TextureAspect) -> MTLBlitOption {
    match (format, aspect) {
        (
            TextureFormat::Depth24PlusStencil8 | TextureFormat::Depth32FloatStencil8,
            TextureAspect::DepthOnly,
        ) => MTLBlitOption::DepthFromDepthStencil,
        (
            TextureFormat::Depth24PlusStencil8 | TextureFormat::Depth32FloatStencil8,
            TextureAspect::StencilOnly,
        ) => MTLBlitOption::StencilFromDepthStencil,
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
