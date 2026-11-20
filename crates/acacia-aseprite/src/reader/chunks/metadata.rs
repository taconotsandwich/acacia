use std::collections::VecDeque;

use crate::{
    AsepriteError, BlendMode, ColorProfile, ExternalFile, ExternalFileKind, ExternalTilesetLink,
    Layer, LayerKind, PaletteEntry, PixelEncoding, PixelImage, Slice, SliceKey, Tag, TagDirection,
    Tileset, UserData,
};

use super::super::bytes::ByteReader;
use super::super::state::{ParseState, UserTarget};
use super::cel::{checked_image_length, decompress_exact};

pub(super) fn parse_layer(
    reader: &mut ByteReader<'_>,
    state: &mut ParseState,
    frame: usize,
) -> Result<(), AsepriteError> {
    if frame != 0 {
        return Err(AsepriteError::invalid(
            reader.offset(),
            "layer chunks are only valid in the first frame",
        ));
    }
    let flags_offset = reader.offset();
    let flags = reader.u16()?;
    if flags & !0x7f != 0 {
        return Err(AsepriteError::unsupported(
            flags_offset,
            format!("layer flags contain unknown bits {:#x}", flags & !0x7f),
        ));
    }
    let layer_type_offset = reader.offset();
    let layer_type = reader.u16()?;
    let child_level = reader.u16()?;
    reader.reserved_zero(4)?;
    let encoded_blend_mode = parse_blend_mode(reader)?;
    let encoded_opacity = reader.u8()?;
    reader.reserved_zero(3)?;
    let name = reader.string()?;
    let kind = match layer_type {
        0 => LayerKind::Image,
        1 => LayerKind::Group,
        2 => LayerKind::Tilemap {
            tileset_id: reader.u32()?,
        },
        other => {
            return Err(AsepriteError::unsupported(
                layer_type_offset,
                format!("layer type {other}"),
            ));
        }
    };
    if flags & 64 != 0 && !matches!(kind, LayerKind::Image) {
        return Err(AsepriteError::invalid(
            flags_offset,
            "reference flag is only valid on image layers",
        ));
    }
    let uuid = if state.document.header.layer_uuids {
        Some(reader.uuid()?)
    } else {
        None
    };
    validate_child_level(state, child_level, flags_offset)?;
    let background = flags & 8 != 0;
    let group_without_separate_compositing =
        matches!(kind, LayerKind::Group) && !state.document.header.separate_group_compositing;
    if group_without_separate_compositing
        && (encoded_blend_mode != BlendMode::Normal || encoded_opacity != 0)
    {
        return Err(AsepriteError::invalid(
            flags_offset,
            "pass-through group must encode normal blend mode and zero opacity",
        ));
    }
    let (blend_mode, opacity) = if background || group_without_separate_compositing {
        (BlendMode::Normal, 255)
    } else {
        (encoded_blend_mode, encoded_opacity)
    };
    let layer = Layer {
        visible: flags & 1 != 0,
        editable: flags & 2 != 0,
        movement_locked: flags & 4 != 0,
        background,
        prefer_linked_cels: flags & 16 != 0,
        collapsed: flags & 32 != 0,
        reference: flags & 64 != 0,
        child_level,
        blend_mode,
        opacity,
        name,
        kind,
        uuid,
        user_data: UserData::default(),
    };
    let index = state.document.layers.len();
    state.document.layers.push(layer);
    state.last_target = Some(UserTarget::Layer(index));
    Ok(())
}

fn validate_child_level(
    state: &ParseState,
    child_level: u16,
    offset: usize,
) -> Result<(), AsepriteError> {
    if state.document.layers.is_empty() && child_level != 0 {
        return Err(AsepriteError::invalid(
            offset,
            "first layer must have child level zero",
        ));
    }
    if let Some(previous) = state.document.layers.last() {
        if child_level > previous.child_level.saturating_add(1) {
            return Err(AsepriteError::invalid(
                offset,
                format!(
                    "layer child level jumps from {} to {child_level}",
                    previous.child_level
                ),
            ));
        }
        if child_level > previous.child_level && !matches!(previous.kind, LayerKind::Group) {
            return Err(AsepriteError::invalid(
                offset,
                "only a group layer can own child layers",
            ));
        }
    }
    Ok(())
}

fn parse_blend_mode(reader: &mut ByteReader<'_>) -> Result<BlendMode, AsepriteError> {
    let offset = reader.offset();
    Ok(match reader.u16()? {
        0 => BlendMode::Normal,
        1 => BlendMode::Multiply,
        2 => BlendMode::Screen,
        3 => BlendMode::Overlay,
        4 => BlendMode::Darken,
        5 => BlendMode::Lighten,
        6 => BlendMode::ColorDodge,
        7 => BlendMode::ColorBurn,
        8 => BlendMode::HardLight,
        9 => BlendMode::SoftLight,
        10 => BlendMode::Difference,
        11 => BlendMode::Exclusion,
        12 => BlendMode::Hue,
        13 => BlendMode::Saturation,
        14 => BlendMode::Color,
        15 => BlendMode::Luminosity,
        16 => BlendMode::Addition,
        17 => BlendMode::Subtract,
        18 => BlendMode::Divide,
        other => {
            return Err(AsepriteError::unsupported(
                offset,
                format!("blend mode {other}"),
            ));
        }
    })
}

pub(super) fn parse_color_profile(
    reader: &mut ByteReader<'_>,
    state: &mut ParseState,
) -> Result<(), AsepriteError> {
    let profile_offset = reader.offset();
    let profile_type = reader.u16()?;
    let flags = reader.u16()?;
    if flags & !1 != 0 {
        return Err(AsepriteError::unsupported(
            profile_offset + 2,
            format!("color-profile flags contain unknown bits {:#x}", flags & !1),
        ));
    }
    let gamma = reader.fixed()?;
    let fixed_gamma = if flags & 1 != 0 {
        if !gamma.is_finite() || gamma <= 0.0 {
            return Err(AsepriteError::invalid(
                profile_offset + 4,
                "color-profile gamma must be finite and greater than zero",
            ));
        }
        Some(gamma)
    } else {
        None
    };
    reader.reserved_zero(8)?;
    state.document.header.color_profile = match profile_type {
        0 => fixed_gamma.map_or(ColorProfile::None, |gamma| ColorProfile::Srgb {
            fixed_gamma: Some(gamma),
        }),
        1 => ColorProfile::Srgb { fixed_gamma },
        2 => {
            let length = usize::try_from(reader.u32()?).map_err(|_| AsepriteError::Limit {
                message: "ICC profile length does not fit usize".to_string(),
            })?;
            let data = reader.bytes(length)?.to_vec();
            moxcms::ColorProfile::new_from_slice(&data).map_err(|error| {
                AsepriteError::invalid(
                    profile_offset,
                    format!("invalid embedded ICC profile: {error}"),
                )
            })?;
            ColorProfile::Icc { fixed_gamma, data }
        }
        other => {
            return Err(AsepriteError::unsupported(
                profile_offset,
                format!("color-profile type {other}"),
            ));
        }
    };
    state.last_target = None;
    Ok(())
}

pub(super) fn parse_external_files(
    reader: &mut ByteReader<'_>,
    state: &mut ParseState,
) -> Result<(), AsepriteError> {
    let count = checked_count(reader.u32()?, "external files")?;
    reader.reserved_zero(8)?;
    for _ in 0..count {
        let id_offset = reader.offset();
        let id = reader.u32()?;
        let kind_offset = reader.offset();
        let kind = match reader.u8()? {
            0 => ExternalFileKind::Palette,
            1 => ExternalFileKind::Tileset,
            2 => ExternalFileKind::PropertyExtension,
            3 => ExternalFileKind::TileManagementExtension,
            other => {
                return Err(AsepriteError::unsupported(
                    kind_offset,
                    format!("external-file type {other}"),
                ));
            }
        };
        reader.reserved_zero(7)?;
        let name = reader.string()?;
        if state
            .document
            .external_files
            .iter()
            .any(|entry| entry.id == id)
        {
            return Err(AsepriteError::invalid(
                id_offset,
                format!("duplicate external-file id {id}"),
            ));
        }
        state
            .document
            .external_files
            .push(ExternalFile { id, kind, name });
    }
    state.last_target = None;
    Ok(())
}

pub(super) fn parse_tags(
    reader: &mut ByteReader<'_>,
    state: &mut ParseState,
) -> Result<(), AsepriteError> {
    let count = usize::from(reader.u16()?);
    reader.reserved_zero(8)?;
    let first = state.document.tags.len();
    for _ in 0..count {
        let from_frame = reader.u16()?;
        let to_frame = reader.u16()?;
        let direction_offset = reader.offset();
        let direction = match reader.u8()? {
            0 => TagDirection::Forward,
            1 => TagDirection::Reverse,
            2 => TagDirection::PingPong,
            3 => TagDirection::PingPongReverse,
            other => {
                return Err(AsepriteError::unsupported(
                    direction_offset,
                    format!("tag direction {other}"),
                ));
            }
        };
        let repeat_count = reader.u16()?;
        reader.reserved_zero(6)?;
        let _tag_color = reader.bytes(3)?;
        if reader.u8()? != 0 {
            return Err(AsepriteError::invalid(
                reader.offset().saturating_sub(1),
                "tag extra byte must be zero",
            ));
        }
        let name = reader.string()?;
        state.document.tags.push(Tag {
            from_frame,
            to_frame,
            direction,
            repeat_count,
            name,
            user_data: UserData::default(),
        });
    }
    state.pending_user_targets = (first..state.document.tags.len())
        .map(UserTarget::Tag)
        .collect::<VecDeque<_>>();
    state.pending_user_data_started = false;
    state.last_target = None;
    Ok(())
}

pub(super) fn parse_palette(
    reader: &mut ByteReader<'_>,
    state: &mut ParseState,
) -> Result<(), AsepriteError> {
    let size = checked_count(reader.u32()?, "palette entries")?;
    if size == 0 {
        return Err(AsepriteError::invalid(
            reader.offset().saturating_sub(4),
            "palette size must be nonzero",
        ));
    }
    let first = checked_count(reader.u32()?, "first palette index")?;
    let last = checked_count(reader.u32()?, "last palette index")?;
    reader.reserved_zero(8)?;
    if first > last || last >= size {
        return Err(AsepriteError::invalid(
            reader.offset().saturating_sub(16),
            format!("palette update range {first}..={last} is outside size {size}"),
        ));
    }
    state.palette.resize(
        size,
        PaletteEntry {
            rgba: [0, 0, 0, 255],
            name: None,
        },
    );
    for entry in &mut state.palette[first..=last] {
        let flags_offset = reader.offset();
        let flags = reader.u16()?;
        if flags & !1 != 0 {
            return Err(AsepriteError::unsupported(
                flags_offset,
                format!("palette-entry flags contain unknown bits {:#x}", flags & !1),
            ));
        }
        let rgba = [reader.u8()?, reader.u8()?, reader.u8()?, reader.u8()?];
        let name = (flags & 1 != 0).then(|| reader.string()).transpose()?;
        *entry = PaletteEntry { rgba, name };
    }
    state.palette_seen = true;
    state.last_target = Some(UserTarget::Document);
    Ok(())
}

pub(super) fn parse_current_compact_palette(
    reader: &mut ByteReader<'_>,
    state: &mut ParseState,
) -> Result<(), AsepriteError> {
    if state.palette.len() > 256 {
        return Err(AsepriteError::invalid(
            reader.offset(),
            "compact palette chunk cannot encode more than 256 entries",
        ));
    }
    let packet_count = usize::from(reader.u16()?);
    let mut index = 0usize;
    for _ in 0..packet_count {
        index = index
            .checked_add(usize::from(reader.u8()?))
            .ok_or_else(|| AsepriteError::Limit {
                message: "compact palette index overflow".to_string(),
            })?;
        let encoded_count = reader.u8()?;
        let count = if encoded_count == 0 {
            256
        } else {
            usize::from(encoded_count)
        };
        let end = index
            .checked_add(count)
            .ok_or_else(|| AsepriteError::Limit {
                message: "compact palette range overflow".to_string(),
            })?;
        if end > 256 {
            return Err(AsepriteError::invalid(
                reader.offset(),
                "compact palette packet exceeds entry 255",
            ));
        }
        if end > state.palette.len() {
            state.palette.resize(
                end,
                PaletteEntry {
                    rgba: [0, 0, 0, 255],
                    name: None,
                },
            );
        }
        for entry in &mut state.palette[index..end] {
            entry.rgba = [reader.u8()?, reader.u8()?, reader.u8()?, 255];
            entry.name = None;
        }
        index = end;
    }
    state.palette_seen = true;
    state.last_target = Some(UserTarget::Document);
    Ok(())
}

pub(super) fn parse_slice(
    reader: &mut ByteReader<'_>,
    state: &mut ParseState,
) -> Result<(), AsepriteError> {
    let key_count = checked_count(reader.u32()?, "slice keys")?;
    if key_count == 0 {
        return Err(AsepriteError::invalid(
            reader.offset().saturating_sub(4),
            "slice must contain at least one key",
        ));
    }
    let flags_offset = reader.offset();
    let flags = reader.u32()?;
    if flags & !3 != 0 {
        return Err(AsepriteError::unsupported(
            flags_offset,
            format!("slice flags contain unknown bits {:#x}", flags & !3),
        ));
    }
    reader.reserved_zero(4)?;
    let name = reader.string()?;
    let mut keys = Vec::with_capacity(key_count);
    let mut previous_frame = None;
    for _ in 0..key_count {
        let frame_offset = reader.offset();
        let frame = reader.u32()?;
        if previous_frame.is_some_and(|previous| frame <= previous) {
            return Err(AsepriteError::invalid(
                frame_offset,
                "slice keys must have strictly increasing frame numbers",
            ));
        }
        previous_frame = Some(frame);
        let origin = [reader.i32()?, reader.i32()?];
        let size = [reader.u32()?, reader.u32()?];
        let center = (flags & 1 != 0)
            .then(|| -> Result<[i32; 4], AsepriteError> {
                let x = reader.i32()?;
                let y = reader.i32()?;
                let width = i32::try_from(reader.u32()?).map_err(|_| AsepriteError::Limit {
                    message: "slice center width exceeds i32".to_string(),
                })?;
                let height = i32::try_from(reader.u32()?).map_err(|_| AsepriteError::Limit {
                    message: "slice center height exceeds i32".to_string(),
                })?;
                Ok([x, y, width, height])
            })
            .transpose()?
            .filter(|center| center[2] > 0 && center[3] > 0);
        let pivot = (flags & 2 != 0)
            .then(|| -> Result<[i32; 2], AsepriteError> { Ok([reader.i32()?, reader.i32()?]) })
            .transpose()?;
        keys.push(SliceKey {
            frame,
            origin,
            size,
            center,
            pivot,
        });
    }
    let index = state.document.slices.len();
    state.document.slices.push(Slice {
        name,
        keys,
        user_data: UserData::default(),
    });
    state.last_target = Some(UserTarget::Slice(index));
    Ok(())
}

pub(super) fn parse_tileset(
    reader: &mut ByteReader<'_>,
    state: &mut ParseState,
) -> Result<(), AsepriteError> {
    let id_offset = reader.offset();
    let id = reader.u32()?;
    let flags_offset = reader.offset();
    let flags = reader.u32()?;
    if flags & !0x3f != 0 {
        return Err(AsepriteError::unsupported(
            flags_offset,
            format!("tileset flags contain unknown bits {:#x}", flags & !0x3f),
        ));
    }
    let tile_count = reader.u32()?;
    let tile_count_usize = checked_count(tile_count, "tileset tiles")?;
    let tile_width = reader.u16()?;
    let tile_height = reader.u16()?;
    let base_index = reader.i16()?;
    reader.reserved_zero(14)?;
    let name = reader.string()?;
    if tile_count == 0 || tile_width == 0 || tile_height == 0 {
        return Err(AsepriteError::invalid(
            id_offset,
            "tileset count and dimensions must be nonzero",
        ));
    }
    if state
        .document
        .tilesets
        .iter()
        .any(|tileset| tileset.id == id)
    {
        return Err(AsepriteError::invalid(
            id_offset,
            format!("duplicate tileset id {id}"),
        ));
    }
    let external = (flags & 1 != 0)
        .then(|| -> Result<ExternalTilesetLink, AsepriteError> {
            Ok(ExternalTilesetLink {
                external_file_id: reader.u32()?,
                tileset_id: reader.u32()?,
            })
        })
        .transpose()?;
    let image = if flags & 2 != 0 {
        let data_length = usize::try_from(reader.u32()?).map_err(|_| AsepriteError::Limit {
            message: "tileset compressed length does not fit usize".to_string(),
        })?;
        let mut compressed = reader.subreader(data_length)?;
        let height = u32::from(tile_height)
            .checked_mul(tile_count)
            .ok_or_else(|| AsepriteError::Limit {
                message: "tileset image height overflow".to_string(),
            })?;
        let expected = checked_image_length(
            u32::from(tile_width),
            height,
            state.document.header.color_mode.bytes_per_pixel(),
        )?;
        let pixels = decompress_exact(&mut compressed, expected, "tileset image")?;
        Some(PixelImage {
            width: u32::from(tile_width),
            height,
            encoding: PixelEncoding::Document,
            pixels,
        })
    } else {
        None
    };
    if external.is_none() && image.is_none() {
        return Err(AsepriteError::invalid(
            flags_offset,
            "tileset has neither an external link nor embedded pixels",
        ));
    }
    let tile_user_data = vec![UserData::default(); tile_count_usize];
    let index = state.document.tilesets.len();
    state.document.tilesets.push(Tileset {
        id,
        empty_tile_is_zero: flags & 4 != 0,
        auto_match_x_flip: flags & 8 != 0,
        auto_match_y_flip: flags & 16 != 0,
        auto_match_diagonal_flip: flags & 32 != 0,
        tile_count,
        tile_width,
        tile_height,
        base_index,
        name,
        external,
        image,
        user_data: UserData::default(),
        tile_user_data,
    });
    let mut pending = VecDeque::with_capacity(tile_count_usize.saturating_add(1));
    pending.push_back(UserTarget::Tileset(index));
    pending.extend((0..tile_count_usize).map(|tile| UserTarget::Tile {
        tileset: index,
        tile,
    }));
    state.pending_user_targets = pending;
    state.pending_user_data_started = false;
    state.last_target = None;
    Ok(())
}

fn checked_count(value: u32, label: &str) -> Result<usize, AsepriteError> {
    let count = usize::try_from(value).map_err(|_| AsepriteError::Limit {
        message: format!("{label} count does not fit usize"),
    })?;
    if count > 1_000_000 {
        return Err(AsepriteError::Limit {
            message: format!("{label} count {count} exceeds 1000000"),
        });
    }
    Ok(count)
}
