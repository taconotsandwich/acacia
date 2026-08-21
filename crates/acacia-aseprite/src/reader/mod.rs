mod bytes;
mod chunks;
mod properties;
mod state;

use std::collections::HashSet;

use crate::{
    AsepriteDocument, AsepriteError, AsepriteHeader, CelContent, ColorMode, ColorProfile, Grid,
    LayerKind, PixelRatio, UserData,
};

use bytes::ByteReader;
use chunks::parse_chunk;
use state::ParseState;

const FILE_MAGIC: u16 = 0xa5e0;
const FRAME_MAGIC: u16 = 0xf1fa;
const HEADER_SIZE: usize = 128;
const FRAME_HEADER_SIZE: usize = 16;
const CHUNK_HEADER_SIZE: usize = 6;
const MAX_FILE_SIZE: usize = 1024 * 1024 * 1024;
const MAX_CHUNKS_PER_FRAME: usize = 1_000_000;

pub fn decode_document(bytes: &[u8]) -> Result<AsepriteDocument, AsepriteError> {
    if bytes.len() > MAX_FILE_SIZE {
        return Err(AsepriteError::Limit {
            message: format!("file size {} exceeds {MAX_FILE_SIZE}", bytes.len()),
        });
    }
    let mut reader = ByteReader::new(bytes);
    let declared_size = usize::try_from(reader.u32()?).map_err(|_| AsepriteError::Limit {
        message: "declared file size does not fit usize".to_string(),
    })?;
    if declared_size != bytes.len() {
        return Err(AsepriteError::invalid(
            0,
            format!(
                "declared file size {declared_size} does not match {}",
                bytes.len()
            ),
        ));
    }
    let magic_offset = reader.offset();
    if reader.u16()? != FILE_MAGIC {
        return Err(AsepriteError::invalid(magic_offset, "invalid file magic"));
    }
    let frame_count = usize::from(reader.u16()?);
    if frame_count == 0 {
        return Err(AsepriteError::invalid(6, "document has no frames"));
    }
    let width = u32::from(reader.u16()?);
    let height = u32::from(reader.u16()?);
    if width == 0 || height == 0 {
        return Err(AsepriteError::invalid(
            8,
            "canvas dimensions must be nonzero",
        ));
    }
    let depth_offset = reader.offset();
    let color_mode = match reader.u16()? {
        8 => ColorMode::Indexed,
        16 => ColorMode::Grayscale,
        32 => ColorMode::Rgba,
        other => {
            return Err(AsepriteError::unsupported(
                depth_offset,
                format!("color depth {other}"),
            ));
        }
    };
    chunks::checked_image_length(width, height, 4)?;
    let flags_offset = reader.offset();
    let flags = reader.u32()?;
    if flags & !7 != 0 {
        return Err(AsepriteError::unsupported(
            flags_offset,
            format!("file flags contain unknown bits {:#x}", flags & !7),
        ));
    }
    if flags & 1 == 0 {
        return Err(AsepriteError::unsupported(
            flags_offset,
            "file does not use the current layer-opacity semantics",
        ));
    }
    let _header_speed = reader.u16()?;
    reader.reserved_zero(8)?;
    let transparent_palette_index = reader.u8()?;
    reader.reserved_zero(3)?;
    let encoded_colors = reader.u16()?;
    if encoded_colors == 0 {
        return Err(AsepriteError::invalid(
            reader.offset().saturating_sub(2),
            "palette size must be explicit",
        ));
    }
    let palette_size = usize::from(encoded_colors);
    let pixel_width = reader.u8()?;
    let pixel_height = reader.u8()?;
    if pixel_width == 0 || pixel_height == 0 {
        return Err(AsepriteError::invalid(
            reader.offset().saturating_sub(2),
            "pixel ratio dimensions must be explicit and nonzero",
        ));
    }
    let pixel_ratio = PixelRatio {
        width: pixel_width,
        height: pixel_height,
    };
    let grid = Grid {
        x: reader.i16()?,
        y: reader.i16()?,
        width: reader.u16()?,
        height: reader.u16()?,
    };
    reader.reserved_zero(84)?;
    debug_assert_eq!(reader.offset(), HEADER_SIZE);

    let header = AsepriteHeader {
        width,
        height,
        color_mode,
        transparent_palette_index,
        pixel_ratio,
        grid,
        color_profile: ColorProfile::None,
        separate_group_compositing: flags & 2 != 0,
        layer_uuids: flags & 4 != 0,
    };
    let mut state = ParseState::new(header, palette_size);
    for frame_index in 0..frame_count {
        parse_frame(&mut reader, &mut state, frame_index)?;
    }
    reader.finish("Aseprite file")?;
    validate_document(&state)?;
    Ok(state.document)
}

fn parse_frame(
    reader: &mut ByteReader<'_>,
    state: &mut ParseState,
    expected_frame: usize,
) -> Result<(), AsepriteError> {
    let frame_offset = reader.offset();
    let frame_size = usize::try_from(reader.u32()?).map_err(|_| AsepriteError::Limit {
        message: "frame size does not fit usize".to_string(),
    })?;
    if frame_size < FRAME_HEADER_SIZE {
        return Err(AsepriteError::invalid(
            frame_offset,
            format!("frame size {frame_size} is smaller than {FRAME_HEADER_SIZE}"),
        ));
    }
    let mut frame_reader = reader.subreader(frame_size - 4)?;
    let magic_offset = frame_reader.offset();
    if frame_reader.u16()? != FRAME_MAGIC {
        return Err(AsepriteError::invalid(magic_offset, "invalid frame magic"));
    }
    let _ignored_chunk_count = frame_reader.u16()?;
    let duration_offset = frame_reader.offset();
    let duration_ms = frame_reader.u16()?;
    if duration_ms == 0 {
        return Err(AsepriteError::invalid(
            duration_offset,
            "frame duration must be greater than zero",
        ));
    }
    frame_reader.reserved_zero(2)?;
    let current_chunk_count =
        usize::try_from(frame_reader.u32()?).map_err(|_| AsepriteError::Limit {
            message: "frame chunk count does not fit usize".to_string(),
        })?;
    let chunk_count = current_chunk_count;
    if chunk_count > MAX_CHUNKS_PER_FRAME {
        return Err(AsepriteError::Limit {
            message: format!("frame chunk count {chunk_count} exceeds {MAX_CHUNKS_PER_FRAME}"),
        });
    }
    let frame = state.begin_frame(duration_ms);
    debug_assert_eq!(frame, expected_frame);
    for _ in 0..chunk_count {
        let chunk_offset = frame_reader.offset();
        let chunk_size =
            usize::try_from(frame_reader.u32()?).map_err(|_| AsepriteError::Limit {
                message: "chunk size does not fit usize".to_string(),
            })?;
        if chunk_size < CHUNK_HEADER_SIZE {
            return Err(AsepriteError::invalid(
                chunk_offset,
                format!("chunk size {chunk_size} is smaller than {CHUNK_HEADER_SIZE}"),
            ));
        }
        let chunk_type = frame_reader.u16()?;
        let mut chunk_reader = frame_reader.subreader(chunk_size - CHUNK_HEADER_SIZE)?;
        parse_chunk(chunk_type, &mut chunk_reader, state, frame)?;
        chunk_reader.finish(&format!("chunk {chunk_type:#06x}"))?;
    }
    let frame_end = frame_reader.offset();
    frame_reader.finish("frame")?;
    state.end_frame(frame, frame_end)?;
    Ok(())
}

fn validate_document(state: &ParseState) -> Result<(), AsepriteError> {
    let document = &state.document;
    if document.layers.is_empty() {
        return Err(AsepriteError::invalid(0, "document has no layers"));
    }
    if matches!(document.header.color_mode, ColorMode::Indexed) && !state.palette_seen {
        return Err(AsepriteError::invalid(
            0,
            "indexed document has no palette chunk",
        ));
    }
    if matches!(document.header.color_mode, ColorMode::Indexed)
        && usize::from(document.header.transparent_palette_index) >= state.palette.len()
    {
        return Err(AsepriteError::invalid(
            0,
            "transparent palette index is outside the palette",
        ));
    }
    for (frame_index, frame) in document.frames.iter().enumerate() {
        let mut cel_layers = HashSet::new();
        for cel in &frame.cels {
            if !cel_layers.insert(cel.layer_index) {
                return Err(AsepriteError::invalid(
                    0,
                    format!(
                        "frame {frame_index} has multiple cels for layer {}",
                        cel.layer_index
                    ),
                ));
            }
            if let CelContent::Linked { frame_index: link } = cel.content {
                if usize::from(link) >= frame_index {
                    return Err(AsepriteError::invalid(
                        0,
                        format!(
                            "frame {frame_index} cel on layer {} links to non-previous frame {link}",
                            cel.layer_index
                        ),
                    ));
                }
                if !document.frames[usize::from(link)]
                    .cels
                    .iter()
                    .any(|target| target.layer_index == cel.layer_index)
                {
                    return Err(AsepriteError::invalid(
                        0,
                        format!(
                            "frame {frame_index} cel on layer {} links to an absent cel in frame {link}",
                            cel.layer_index
                        ),
                    ));
                }
            }
            let layer = &document.layers[usize::from(cel.layer_index)];
            if layer.reference && cel.precise_bounds.is_none() {
                return Err(AsepriteError::invalid(
                    0,
                    format!(
                        "frame {frame_index} reference cel on layer {} has no precise bounds",
                        cel.layer_index
                    ),
                ));
            }
            validate_user_data(document, &cel.user_data, "cel")?;
        }
    }
    for (index, tag) in document.tags.iter().enumerate() {
        if tag.from_frame > tag.to_frame || usize::from(tag.to_frame) >= document.frames.len() {
            return Err(AsepriteError::invalid(
                0,
                format!(
                    "tag {index} has invalid frame range {}..={}",
                    tag.from_frame, tag.to_frame
                ),
            ));
        }
    }
    for (index, slice) in document.slices.iter().enumerate() {
        for key in &slice.keys {
            if usize::try_from(key.frame)
                .ok()
                .is_none_or(|frame| frame >= document.frames.len())
            {
                return Err(AsepriteError::invalid(
                    0,
                    format!(
                        "slice {index} has key outside the document at frame {}",
                        key.frame
                    ),
                ));
            }
            if let Some(center) = key.center {
                let right = i64::from(center[0]) + i64::from(center[2]);
                let bottom = i64::from(center[1]) + i64::from(center[3]);
                if center[0] < 0
                    || center[1] < 0
                    || right > i64::from(key.size[0])
                    || bottom > i64::from(key.size[1])
                {
                    return Err(AsepriteError::invalid(
                        0,
                        format!("slice {index} has center bounds outside its slice bounds"),
                    ));
                }
            }
        }
        validate_user_data(document, &slice.user_data, "slice")?;
    }
    let mut layer_uuids = HashSet::new();
    for (index, layer) in document.layers.iter().enumerate() {
        if let Some(uuid) = layer.uuid {
            if !layer_uuids.insert(uuid) {
                return Err(AsepriteError::invalid(
                    0,
                    format!("layer {index} duplicates another layer UUID"),
                ));
            }
        }
        if let LayerKind::Tilemap { tileset_id } = layer.kind {
            if !document
                .tilesets
                .iter()
                .any(|tileset| tileset.id == tileset_id)
            {
                return Err(AsepriteError::invalid(
                    0,
                    format!("tilemap layer {index} references missing tileset id {tileset_id}"),
                ));
            }
        }
        validate_user_data(document, &layer.user_data, "layer")?;
    }
    for tileset in &document.tilesets {
        if !tileset.empty_tile_is_zero {
            return Err(AsepriteError::unsupported(
                0,
                format!(
                    "tileset {} does not use the current zero-empty tile representation",
                    tileset.id
                ),
            ));
        }
        if let Some(link) = tileset.external {
            let Some(external) = document
                .external_files
                .iter()
                .find(|entry| entry.id == link.external_file_id)
            else {
                return Err(AsepriteError::invalid(
                    0,
                    format!(
                        "tileset {} references missing external file {}",
                        tileset.id, link.external_file_id
                    ),
                ));
            };
            if !matches!(external.kind, crate::ExternalFileKind::Tileset) {
                return Err(AsepriteError::invalid(
                    0,
                    format!(
                        "tileset {} references a non-tileset external file",
                        tileset.id
                    ),
                ));
            }
        }
        if tileset.tile_user_data.len() != tileset.tile_count as usize {
            return Err(AsepriteError::invalid(
                0,
                format!("tileset {} has the wrong tile user-data count", tileset.id),
            ));
        }
        if let Some(image) = &tileset.image {
            let expected_height = u32::from(tileset.tile_height)
                .checked_mul(tileset.tile_count)
                .ok_or_else(|| AsepriteError::Limit {
                    message: format!("tileset {} image height overflow", tileset.id),
                })?;
            if image.width != u32::from(tileset.tile_width) || image.height != expected_height {
                return Err(AsepriteError::invalid(
                    0,
                    format!(
                        "tileset {} image dimensions do not match its tiles",
                        tileset.id
                    ),
                ));
            }
        }
        validate_user_data(document, &tileset.user_data, "tileset")?;
        for user_data in &tileset.tile_user_data {
            validate_user_data(document, user_data, "tile")?;
        }
    }
    for tag in &document.tags {
        validate_user_data(document, &tag.user_data, "tag")?;
    }
    validate_user_data(document, &document.user_data, "document")?;
    validate_tilemap_cells(document)?;
    let tile_management_entries = document
        .external_files
        .iter()
        .filter(|entry| matches!(entry.kind, crate::ExternalFileKind::TileManagementExtension))
        .count();
    if tile_management_entries > 1 {
        return Err(AsepriteError::invalid(
            0,
            "document has multiple tile-management extension entries",
        ));
    }
    Ok(())
}

fn validate_tilemap_cells(document: &AsepriteDocument) -> Result<(), AsepriteError> {
    for (frame_index, frame) in document.frames.iter().enumerate() {
        for cel in &frame.cels {
            let CelContent::Tilemap(tilemap) = &cel.content else {
                continue;
            };
            let LayerKind::Tilemap { tileset_id } =
                document.layers[usize::from(cel.layer_index)].kind
            else {
                return Err(AsepriteError::invalid(
                    0,
                    "tilemap cel belongs to an image layer",
                ));
            };
            let tileset = document
                .tilesets
                .iter()
                .find(|tileset| tileset.id == tileset_id)
                .ok_or_else(|| {
                    AsepriteError::invalid(0, "tilemap cel references a missing tileset")
                })?;
            if let Some((cell_index, cell)) = tilemap
                .cells
                .iter()
                .enumerate()
                .find(|(_, cell)| cell.tile_id >= tileset.tile_count && cell.tile_id != 0)
            {
                return Err(AsepriteError::invalid(
                    0,
                    format!(
                        "frame {frame_index} tilemap cell {cell_index} references tile {} outside tileset {}",
                        cell.tile_id, tileset.id
                    ),
                ));
            }
        }
    }
    Ok(())
}

fn validate_user_data(
    document: &AsepriteDocument,
    user_data: &UserData,
    label: &str,
) -> Result<(), AsepriteError> {
    for key in user_data
        .property_maps
        .keys()
        .copied()
        .filter(|key| *key != 0)
    {
        let valid = document.external_files.iter().any(|entry| {
            entry.id == key && matches!(entry.kind, crate::ExternalFileKind::PropertyExtension)
        });
        if !valid {
            return Err(AsepriteError::invalid(
                0,
                format!("{label} user data references missing property-extension id {key}"),
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/reader/mod.rs"]
mod tests;
