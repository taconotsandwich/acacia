use std::io::Read;

use flate2::read::ZlibDecoder;

use crate::{
    AsepriteError, Cel, CelContent, CelPreciseBounds, ColorMode, PixelEncoding, PixelImage,
    TilemapCel, TilemapCell, UserData,
};

use super::super::bytes::ByteReader;
use super::super::state::{ParseState, UserTarget};

const MAX_DECOMPRESSED_BYTES: usize = 512 * 1024 * 1024;

pub(super) fn parse_cel(
    reader: &mut ByteReader<'_>,
    state: &mut ParseState,
    frame: usize,
) -> Result<(), AsepriteError> {
    let layer_offset = reader.offset();
    let layer_index = reader.u16()?;
    let Some(layer) = state.document.layers.get(usize::from(layer_index)) else {
        return Err(AsepriteError::invalid(
            layer_offset,
            format!("cel references missing layer {layer_index}"),
        ));
    };
    if matches!(layer.kind, crate::LayerKind::Group) {
        return Err(AsepriteError::invalid(
            layer_offset,
            format!("cel references group layer {layer_index}"),
        ));
    }
    let x = reader.i16()?;
    let y = reader.i16()?;
    let opacity = reader.u8()?;
    let cel_type_offset = reader.offset();
    let cel_type = reader.u16()?;
    let z_index = reader.i16()?;
    reader.reserved_zero(5)?;
    let content = match cel_type {
        0 => CelContent::Image(parse_image(
            reader,
            state.document.header.color_mode,
            false,
        )?),
        1 => CelContent::Linked {
            frame_index: reader.u16()?,
        },
        2 => CelContent::Image(parse_image(reader, state.document.header.color_mode, true)?),
        3 => CelContent::Tilemap(parse_tilemap(reader)?),
        other => {
            return Err(AsepriteError::unsupported(
                cel_type_offset,
                format!("cel type {other}"),
            ));
        }
    };
    match (&layer.kind, &content) {
        (crate::LayerKind::Image, CelContent::Tilemap(_)) => {
            return Err(AsepriteError::invalid(
                cel_type_offset,
                format!("image layer {layer_index} contains a tilemap cel"),
            ));
        }
        (crate::LayerKind::Tilemap { .. }, CelContent::Image(_)) => {
            return Err(AsepriteError::invalid(
                cel_type_offset,
                format!("tilemap layer {layer_index} contains an image cel"),
            ));
        }
        _ => {}
    }
    let cel = Cel {
        layer_index,
        x,
        y,
        opacity,
        z_index,
        precise_bounds: None,
        content,
        user_data: UserData::default(),
    };
    let cel_index = state.document.frames[frame].cels.len();
    state.document.frames[frame].cels.push(cel);
    state.last_target = Some(UserTarget::Cel {
        frame,
        cel: cel_index,
    });
    Ok(())
}

pub(super) fn parse_cel_extra(
    reader: &mut ByteReader<'_>,
    state: &mut ParseState,
) -> Result<(), AsepriteError> {
    let Some(UserTarget::Cel { frame, cel }) = state.last_target else {
        return Err(AsepriteError::invalid(
            reader.offset(),
            "cel-extra chunk does not follow a cel",
        ));
    };
    let flags_offset = reader.offset();
    let flags = reader.u32()?;
    if flags & !1 != 0 {
        return Err(AsepriteError::unsupported(
            flags_offset,
            format!("cel-extra flags contain unknown bits {:#x}", flags & !1),
        ));
    }
    if flags != 1 {
        return Err(AsepriteError::invalid(
            flags_offset,
            "cel-extra chunk must contain precise bounds",
        ));
    }
    let target = &state.document.frames[frame].cels[cel];
    let layer = &state.document.layers[usize::from(target.layer_index)];
    if !layer.reference {
        return Err(AsepriteError::invalid(
            flags_offset,
            "cel-extra chunk targets a non-reference layer",
        ));
    }
    if target.precise_bounds.is_some() {
        return Err(AsepriteError::invalid(
            flags_offset,
            "reference cel has multiple cel-extra chunks",
        ));
    }
    let bounds = CelPreciseBounds {
        x: reader.fixed()?,
        y: reader.fixed()?,
        width: reader.fixed()?,
        height: reader.fixed()?,
    };
    reader.reserved_zero(16)?;
    if !bounds.x.is_finite()
        || !bounds.y.is_finite()
        || !bounds.width.is_finite()
        || !bounds.height.is_finite()
        || bounds.width < 0.0
        || bounds.height < 0.0
    {
        return Err(AsepriteError::invalid(
            flags_offset,
            "cel precise bounds are not finite non-negative values",
        ));
    }
    state.document.frames[frame].cels[cel].precise_bounds = Some(bounds);
    state.last_target = Some(UserTarget::Cel { frame, cel });
    Ok(())
}

fn parse_image(
    reader: &mut ByteReader<'_>,
    color_mode: ColorMode,
    compressed: bool,
) -> Result<PixelImage, AsepriteError> {
    let width = u32::from(reader.u16()?);
    let height = u32::from(reader.u16()?);
    if width == 0 || height == 0 {
        return Err(AsepriteError::invalid(
            reader.offset().saturating_sub(4),
            "cel image dimensions must be nonzero",
        ));
    }
    let expected = checked_image_length(width, height, color_mode.bytes_per_pixel())?;
    let pixels = if compressed {
        decompress_exact(reader, expected, "cel image")?
    } else {
        reader.bytes(expected)?.to_vec()
    };
    Ok(PixelImage {
        width,
        height,
        encoding: PixelEncoding::Document,
        pixels,
    })
}

fn parse_tilemap(reader: &mut ByteReader<'_>) -> Result<TilemapCel, AsepriteError> {
    let width = u32::from(reader.u16()?);
    let height = u32::from(reader.u16()?);
    if width == 0 || height == 0 {
        return Err(AsepriteError::invalid(
            reader.offset().saturating_sub(4),
            "tilemap dimensions must be nonzero",
        ));
    }
    let bits_offset = reader.offset();
    let bits_per_tile = reader.u16()?;
    if bits_per_tile != 32 {
        return Err(AsepriteError::unsupported(
            bits_offset,
            format!("tilemap uses {bits_per_tile} bits per tile; current format requires 32"),
        ));
    }
    let tile_id_mask = reader.u32()?;
    let flip_x_mask = reader.u32()?;
    let flip_y_mask = reader.u32()?;
    let diagonal_flip_mask = reader.u32()?;
    reader.reserved_zero(10)?;
    validate_tile_masks(
        bits_offset,
        tile_id_mask,
        flip_x_mask,
        flip_y_mask,
        diagonal_flip_mask,
    )?;
    let cell_count = checked_pixel_count(width, height)?;
    let byte_count = cell_count
        .checked_mul(4)
        .ok_or_else(|| AsepriteError::Limit {
            message: "tilemap byte count overflow".to_string(),
        })?;
    let bytes = decompress_exact(reader, byte_count, "tilemap")?;
    let known_mask = tile_id_mask | flip_x_mask | flip_y_mask | diagonal_flip_mask;
    let tile_id_shift = tile_id_mask.trailing_zeros();
    let mut cells = Vec::with_capacity(cell_count);
    for (index, chunk) in bytes.chunks_exact(4).enumerate() {
        let raw = u32::from_le_bytes(chunk.try_into().expect("exact chunk"));
        if raw & !known_mask != 0 {
            return Err(AsepriteError::invalid(
                bits_offset,
                format!("tilemap cell {index} sets bits outside declared masks"),
            ));
        }
        cells.push(TilemapCell {
            tile_id: (raw & tile_id_mask) >> tile_id_shift,
            flip_x: raw & flip_x_mask == flip_x_mask,
            flip_y: raw & flip_y_mask == flip_y_mask,
            diagonal_flip: raw & diagonal_flip_mask == diagonal_flip_mask,
        });
    }
    Ok(TilemapCel {
        width,
        height,
        bits_per_tile,
        tile_id_mask,
        flip_x_mask,
        flip_y_mask,
        diagonal_flip_mask,
        cells,
    })
}

fn validate_tile_masks(
    offset: usize,
    id: u32,
    x: u32,
    y: u32,
    diagonal: u32,
) -> Result<(), AsepriteError> {
    if id == 0 || x == 0 || y == 0 || diagonal == 0 {
        return Err(AsepriteError::invalid(
            offset,
            "tile masks must all be nonzero",
        ));
    }
    let masks = [id, x, y, diagonal];
    for left in 0..masks.len() {
        for right in (left + 1)..masks.len() {
            if masks[left] & masks[right] != 0 {
                return Err(AsepriteError::invalid(offset, "tile masks overlap"));
            }
        }
    }
    Ok(())
}

pub(in crate::reader) fn checked_image_length(
    width: u32,
    height: u32,
    bytes_per_pixel: usize,
) -> Result<usize, AsepriteError> {
    let pixels = checked_pixel_count(width, height)?;
    let bytes = pixels
        .checked_mul(bytes_per_pixel)
        .ok_or_else(|| AsepriteError::Limit {
            message: "pixel byte count overflow".to_string(),
        })?;
    if bytes > MAX_DECOMPRESSED_BYTES {
        return Err(AsepriteError::Limit {
            message: format!("decoded image size {bytes} exceeds {MAX_DECOMPRESSED_BYTES}"),
        });
    }
    Ok(bytes)
}

fn checked_pixel_count(width: u32, height: u32) -> Result<usize, AsepriteError> {
    let count = u64::from(width)
        .checked_mul(u64::from(height))
        .ok_or_else(|| AsepriteError::Limit {
            message: "pixel count overflow".to_string(),
        })?;
    usize::try_from(count).map_err(|_| AsepriteError::Limit {
        message: "pixel count does not fit usize".to_string(),
    })
}

pub(super) fn decompress_exact(
    reader: &mut ByteReader<'_>,
    expected: usize,
    label: &str,
) -> Result<Vec<u8>, AsepriteError> {
    if expected > MAX_DECOMPRESSED_BYTES {
        return Err(AsepriteError::Limit {
            message: format!("decoded {label} size {expected} exceeds {MAX_DECOMPRESSED_BYTES}"),
        });
    }
    let offset = reader.offset();
    let compressed = reader.bytes(reader.remaining())?;
    let mut decoder = ZlibDecoder::new(compressed);
    let mut output = Vec::with_capacity(expected);
    let limit = u64::try_from(expected)
        .map_err(|_| AsepriteError::Limit {
            message: format!("decoded {label} size does not fit u64"),
        })?
        .saturating_add(1);
    (&mut decoder)
        .take(limit)
        .read_to_end(&mut output)
        .map_err(|error| {
            AsepriteError::invalid(offset, format!("invalid {label} zlib data: {error}"))
        })?;
    if output.len() != expected {
        return Err(AsepriteError::invalid(
            offset,
            format!(
                "decoded {label} has {} bytes; expected {expected}",
                output.len()
            ),
        ));
    }
    if decoder.total_in() as usize != compressed.len() {
        return Err(AsepriteError::invalid(
            offset + decoder.total_in() as usize,
            format!("{label} zlib stream has trailing bytes"),
        ));
    }
    Ok(output)
}
