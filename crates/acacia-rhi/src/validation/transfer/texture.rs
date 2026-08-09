use crate::{
    BufferDataLayout, BufferTextureCopyView, Extent3d, ObjectKind, RhiResult, TextureCopyView,
};

use super::super::common::{invalid, require_live, validate_extent};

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
