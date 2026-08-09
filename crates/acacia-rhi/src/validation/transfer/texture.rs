use crate::{
    BufferDataLayout, BufferTextureCopyView, Extent3d, ObjectKind, Origin3d, RhiResult,
    TextureCopyView, TextureDimension,
};

use super::super::common::{invalid, require_live, validate_extent};

/// Whether two regions of one texture subresource share any texel.
///
/// A 3D texture copies a box, so all three axes have to overlap for the regions
/// to collide. Every other dimension copies whole layers, so only the layer
/// interval matters and the x/y origins are free to differ.
#[must_use]
pub fn texture_copy_regions_overlap(
    dimension: TextureDimension,
    source: Origin3d,
    destination: Origin3d,
    size: Extent3d,
) -> bool {
    if dimension == TextureDimension::D3 {
        intervals_overlap(source.x, destination.x, size.width)
            && intervals_overlap(source.y, destination.y, size.height)
            && intervals_overlap(source.z, destination.z, size.depth_or_array_layers)
    } else {
        intervals_overlap(source.z, destination.z, size.depth_or_array_layers)
    }
}

fn intervals_overlap(first: u32, second: u32, length: u32) -> bool {
    first < second.saturating_add(length) && second < first.saturating_add(length)
}

pub(super) fn validate_write_texture(
    operation: usize,
    command: Option<usize>,
    destination: &TextureCopyView,
    layout: BufferDataLayout,
    size: Extent3d,
    data: &[u8],
) -> RhiResult<()> {
    require_live(operation, command, ObjectKind::Texture, destination.texture)?;
    validate_layout(operation, command, layout)?;
    validate_extent(operation, command, size)?;
    if data.is_empty() {
        return Err(invalid(operation, command, "texture upload data is empty"));
    }
    Ok(())
}

pub(super) fn validate_copy_buffer_to_texture(
    operation: usize,
    command: Option<usize>,
    source: &BufferTextureCopyView,
    destination: &TextureCopyView,
    size: Extent3d,
) -> RhiResult<()> {
    require_live(operation, command, ObjectKind::Buffer, source.buffer)?;
    require_live(operation, command, ObjectKind::Texture, destination.texture)?;
    validate_layout(operation, command, source.layout)?;
    validate_extent(operation, command, size)
}

pub(super) fn validate_copy_texture_to_buffer(
    operation: usize,
    command: Option<usize>,
    source: &TextureCopyView,
    destination: &BufferTextureCopyView,
    size: Extent3d,
) -> RhiResult<()> {
    require_live(operation, command, ObjectKind::Texture, source.texture)?;
    require_live(operation, command, ObjectKind::Buffer, destination.buffer)?;
    validate_layout(operation, command, destination.layout)?;
    validate_extent(operation, command, size)
}

pub(super) fn validate_copy_texture_to_texture(
    operation: usize,
    command: Option<usize>,
    source: &TextureCopyView,
    destination: &TextureCopyView,
    size: Extent3d,
) -> RhiResult<()> {
    require_live(operation, command, ObjectKind::Texture, source.texture)?;
    require_live(operation, command, ObjectKind::Texture, destination.texture)?;
    validate_extent(operation, command, size)
}

fn validate_layout(
    operation: usize,
    command: Option<usize>,
    layout: BufferDataLayout,
) -> RhiResult<()> {
    if layout.bytes_per_row == Some(0) || layout.rows_per_image == Some(0) {
        return Err(invalid(
            operation,
            command,
            "texture data layout contains zero",
        ));
    }
    Ok(())
}
