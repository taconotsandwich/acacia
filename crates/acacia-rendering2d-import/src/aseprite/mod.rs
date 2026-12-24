//! Binary `.ase` / `.aseprite` parser.

pub(crate) mod blend;

use std::io::Read;

use flate2::read::ZlibDecoder;

const FILE_HEADER_LEN: usize = 128;
const FRAME_HEADER_LEN: usize = 16;
const CHUNK_HEADER_LEN: usize = 6;
const FILE_MAGIC: u16 = 0xA5E0;
const FRAME_MAGIC: u16 = 0xF1FA;

const CHUNK_OLD_PALETTE_256: u16 = 0x0004;
const CHUNK_OLD_PALETTE_64: u16 = 0x0011;
const CHUNK_LAYER: u16 = 0x2004;
const CHUNK_CEL: u16 = 0x2005;
const CHUNK_PALETTE: u16 = 0x2019;
const CHUNK_SLICE: u16 = 0x2022;
const CHUNK_TILESET: u16 = 0x2023;

pub(crate) const MAX_ASEPRITE_DIMENSION: u16 = 16_384;
pub(crate) const MAX_ASEPRITE_FRAMES: u16 = 4_096;
const MAX_ASEPRITE_LAYERS: usize = 4_096;
const MAX_ASEPRITE_CELS_PER_FRAME: usize = MAX_ASEPRITE_LAYERS;
const MAX_ASEPRITE_TILESETS: usize = 256;
const MAX_ASEPRITE_SLICES: usize = 4_096;
pub(crate) const MAX_ASEPRITE_DECODED_BYTES: usize = 64 * 1024 * 1024;

pub(crate) const TILE_FLIP_X: u8 = 1;
pub(crate) const TILE_FLIP_Y: u8 = 2;
pub(crate) const TILE_FLIP_DIAGONAL: u8 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AsepriteColorDepth {
    Rgba,
    Grayscale,
    Indexed,
}

impl AsepriteColorDepth {
    pub(crate) const fn bytes_per_pixel(self) -> usize {
        match self {
            Self::Rgba => 4,
            Self::Grayscale => 2,
            Self::Indexed => 1,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AsepriteLayerType {
    Normal,
    Group,
    Tilemap,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AsepriteBlendMode {
    Normal,
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
    ColorDodge,
    ColorBurn,
    HardLight,
    SoftLight,
    Difference,
    Exclusion,
    Hue,
    Saturation,
    Color,
    Luminosity,
    Addition,
    Subtract,
    Divide,
}

impl AsepriteBlendMode {
    fn from_raw(raw: u16) -> Self {
        match raw {
            1 => Self::Multiply,
            2 => Self::Screen,
            3 => Self::Overlay,
            4 => Self::Darken,
            5 => Self::Lighten,
            6 => Self::ColorDodge,
            7 => Self::ColorBurn,
            8 => Self::HardLight,
            9 => Self::SoftLight,
            10 => Self::Difference,
            11 => Self::Exclusion,
            12 => Self::Hue,
            13 => Self::Saturation,
            14 => Self::Color,
            15 => Self::Luminosity,
            16 => Self::Addition,
            17 => Self::Subtract,
            18 => Self::Divide,
            _ => Self::Normal,
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct AsepriteLayer {
    pub name: String,
    pub visible: bool,
    pub is_background: bool,
    pub layer_type: AsepriteLayerType,
    pub child_level: u16,
    pub blend_mode: AsepriteBlendMode,
    pub opacity: u8,
    pub tileset_index: Option<u32>,
}

#[derive(Debug, Clone)]
pub(crate) enum AsepriteCelContent {
    Pixels {
        width: u16,
        height: u16,
        data: Vec<u8>,
    },
    Linked {
        target_frame: u16,
    },
    Tilemap {
        width_tiles: u16,
        height_tiles: u16,
        tile_id_mask: u32,
        x_flip_mask: u32,
        y_flip_mask: u32,
        diag_flip_mask: u32,
        tiles: Vec<u32>,
    },
}

#[derive(Debug, Clone)]
pub(crate) struct AsepriteCel {
    pub layer_index: u16,
    pub x: i16,
    pub y: i16,
    pub opacity: u8,
    pub z_index: i16,
    pub content: AsepriteCelContent,
}

#[derive(Debug, Clone)]
pub(crate) struct AsepriteFrame {
    pub cels: Vec<AsepriteCel>,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct AsepriteNineSlice {
    pub center_x: i32,
    pub center_y: i32,
    pub center_width: u32,
    pub center_height: u32,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct AsepriteSliceKey {
    pub frame_number: u32,
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    pub nine_slice: Option<AsepriteNineSlice>,
    pub pivot: Option<[i32; 2]>,
}

#[derive(Debug, Clone)]
pub(crate) struct AsepriteSlice {
    pub name: String,
    pub keys: Vec<AsepriteSliceKey>,
}

impl AsepriteSlice {
    /// Active key at `frame_index`: the latest key with `frame_number <= frame_index`.
    pub(crate) fn key_at(&self, frame_index: usize) -> Option<&AsepriteSliceKey> {
        let target = frame_index as u32;
        self.keys
            .iter()
            .filter(|key| key.frame_number <= target)
            .max_by_key(|key| key.frame_number)
    }
}

#[derive(Debug, Clone)]
pub(crate) struct AsepriteTileset {
    pub id: u32,
    pub tile_width: u16,
    pub tile_height: u16,
    pub pixels: Vec<u8>,
}

#[derive(Debug, Clone)]
pub(crate) struct AsepriteFile {
    pub width: u16,
    pub height: u16,
    pub color_depth: AsepriteColorDepth,
    pub transparent_index: u8,
    pub palette: [[u8; 4]; 256],
    pub layers: Vec<AsepriteLayer>,
    pub tilesets: Vec<AsepriteTileset>,
    pub frames: Vec<AsepriteFrame>,
    pub slices: Vec<AsepriteSlice>,
}

pub(crate) fn parse_aseprite(bytes: &[u8]) -> Result<AsepriteFile, String> {
    if bytes.len() < FILE_HEADER_LEN {
        return Err(format!(
            "file header truncated: expected at least {FILE_HEADER_LEN} bytes, got {}",
            bytes.len()
        ));
    }
    let magic = read_u16(bytes, 4)?;
    if magic != FILE_MAGIC {
        return Err(format!("invalid Aseprite header magic 0x{magic:04X}"));
    }
    let frame_count = read_u16(bytes, 6)?;
    if frame_count == 0 || frame_count > MAX_ASEPRITE_FRAMES {
        return Err(format!(
            "frame count {frame_count} must be in 1..={MAX_ASEPRITE_FRAMES}"
        ));
    }
    let width = read_u16(bytes, 8)?;
    let height = read_u16(bytes, 10)?;
    if width == 0 || height == 0 || width > MAX_ASEPRITE_DIMENSION || height > MAX_ASEPRITE_DIMENSION {
        return Err(format!(
            "canvas dimensions {width}x{height} must be in 1..={MAX_ASEPRITE_DIMENSION}"
        ));
    }
    let raw_depth = read_u16(bytes, 12)?;
    let color_depth = match raw_depth {
        32 => AsepriteColorDepth::Rgba,
        16 => AsepriteColorDepth::Grayscale,
        8 => AsepriteColorDepth::Indexed,
        other => return Err(format!("unsupported Aseprite color depth {other} bpp")),
    };
    let header_flags = read_u32(bytes, 14)?;
    let valid_layer_opacity = (header_flags & 1) != 0;
    let transparent_index = bytes[28];

    let mut palette = [[0, 0, 0, 255]; 256];
    let mut has_new_palette = false;
    let mut layers = Vec::new();
    let mut tilesets = Vec::new();
    let mut frames = Vec::with_capacity(usize::from(frame_count));
    let mut slices = Vec::new();
    let mut remaining_budget = MAX_ASEPRITE_DECODED_BYTES;

    let mut cursor = FILE_HEADER_LEN;
    for frame_idx in 0..usize::from(frame_count) {
        let frame_header = bytes
            .get(cursor..cursor + FRAME_HEADER_LEN)
            .ok_or_else(|| format!("frame {frame_idx} header truncated at byte {cursor}"))?;
        let frame_bytes = usize::try_from(read_u32(frame_header, 0)?)
            .map_err(|_| format!("frame {frame_idx} byte length overflows usize"))?;
        if frame_bytes < FRAME_HEADER_LEN {
            return Err(format!(
                "frame {frame_idx} size {frame_bytes} is smaller than {FRAME_HEADER_LEN} bytes"
            ));
        }
        let frame_end = cursor
            .checked_add(frame_bytes)
            .filter(|&end| end <= bytes.len())
            .ok_or_else(|| format!("frame {frame_idx} extends past end of file"))?;
        let frame_magic = read_u16(frame_header, 4)?;
        if frame_magic != FRAME_MAGIC {
            return Err(format!("frame {frame_idx} has invalid magic 0x{frame_magic:04X}"));
        }
        let old_chunks = read_u16(frame_header, 6)?;
        let new_chunks = read_u32(frame_header, 12)?;
        let chunk_count = usize::try_from(if new_chunks == 0 {
            u32::from(old_chunks)
        } else {
            new_chunks
        })
        .map_err(|_| format!("frame {frame_idx} chunk count overflows usize"))?;
        let max_chunks_in_frame = (frame_bytes - FRAME_HEADER_LEN) / CHUNK_HEADER_LEN;
        if chunk_count > max_chunks_in_frame {
            return Err(format!(
                "frame {frame_idx} declares {chunk_count} chunks in {} payload bytes",
                frame_bytes - FRAME_HEADER_LEN
            ));
        }

        let mut cels = Vec::new();
        let mut chunk_cursor = cursor + FRAME_HEADER_LEN;
        for chunk_idx in 0..chunk_count {
            let chunk_header = bytes
                .get(chunk_cursor..chunk_cursor + CHUNK_HEADER_LEN)
                .ok_or_else(|| format!("frame {frame_idx} chunk {chunk_idx} header truncated"))?;
            let chunk_size = usize::try_from(read_u32(chunk_header, 0)?)
                .map_err(|_| format!("frame {frame_idx} chunk {chunk_idx} size overflows usize"))?;
            if chunk_size < CHUNK_HEADER_LEN {
                return Err(format!(
                    "frame {frame_idx} chunk {chunk_idx} size {chunk_size} is smaller than {CHUNK_HEADER_LEN}"
                ));
            }
            let chunk_end = chunk_cursor
                .checked_add(chunk_size)
                .filter(|&end| end <= frame_end)
                .ok_or_else(|| format!("frame {frame_idx} chunk {chunk_idx} extends past frame boundary"))?;
            let chunk_type = read_u16(chunk_header, 4)?;
            let payload = &bytes[chunk_cursor + CHUNK_HEADER_LEN..chunk_end];

            match chunk_type {
                CHUNK_PALETTE => {
                    parse_palette_chunk(payload, &mut palette)?;
                    has_new_palette = true;
                }
                CHUNK_OLD_PALETTE_256 if !has_new_palette => {
                    parse_old_palette_chunk(payload, &mut palette, false)?;
                }
                CHUNK_OLD_PALETTE_64 if !has_new_palette => {
                    parse_old_palette_chunk(payload, &mut palette, true)?;
                }
                CHUNK_LAYER => {
                    if layers.len() >= MAX_ASEPRITE_LAYERS {
                        return Err(format!("layer count exceeds {MAX_ASEPRITE_LAYERS}"));
                    }
                    layers.push(parse_layer_chunk(payload, valid_layer_opacity)?);
                }
                CHUNK_TILESET => {
                    if tilesets.len() >= MAX_ASEPRITE_TILESETS {
                        return Err(format!("tileset count exceeds {MAX_ASEPRITE_TILESETS}"));
                    }
                    tilesets.push(parse_tileset_chunk(payload, color_depth, &mut remaining_budget)?);
                }
                CHUNK_CEL => {
                    if cels.len() >= MAX_ASEPRITE_CELS_PER_FRAME {
                        return Err(format!(
                            "frame {frame_idx} cel count exceeds {MAX_ASEPRITE_CELS_PER_FRAME}"
                        ));
                    }
                    cels.push(parse_cel_chunk(payload, color_depth, &mut remaining_budget)?);
                }
                CHUNK_SLICE => {
                    if slices.len() >= MAX_ASEPRITE_SLICES {
                        return Err(format!("slice count exceeds {MAX_ASEPRITE_SLICES}"));
                    }
                    slices.push(parse_slice_chunk(payload, width, height)?);
                }
                _ => {}
            }
            chunk_cursor = chunk_end;
        }
        frames.push(AsepriteFrame { cels });
        cursor = frame_end;
    }

    Ok(AsepriteFile {
        width,
        height,
        color_depth,
        transparent_index,
        palette,
        layers,
        tilesets,
        frames,
        slices,
    })
}

fn parse_palette_chunk(payload: &[u8], palette: &mut [[u8; 4]; 256]) -> Result<(), String> {
    if payload.len() < 20 {
        return Err("palette chunk truncated".to_string());
    }
    let first = read_u32(payload, 4)?;
    let last = read_u32(payload, 8)?;
    if first > last {
        return Err(format!("palette chunk first index {first} exceeds last index {last}"));
    }
    let mut pos = 20usize;
    for idx in first..=last {
        let entry = payload
            .get(pos..pos + 6)
            .ok_or_else(|| "palette entry truncated".to_string())?;
        let flags = read_u16(entry, 0)?;
        let rgba = [entry[2], entry[3], entry[4], entry[5]];
        pos += 6;
        if (flags & 1) != 0 {
            let (_, next) = read_string(payload, pos)?;
            pos = next;
        }
        if let Ok(slot) = usize::try_from(idx)
            && slot < palette.len()
        {
            palette[slot] = rgba;
        }
    }
    Ok(())
}

fn parse_old_palette_chunk(payload: &[u8], palette: &mut [[u8; 4]; 256], scale_6bit: bool) -> Result<(), String> {
    let packet_count = read_u16(payload, 0)?;
    let mut pos = 2usize;
    let mut slot = 0usize;
    for _ in 0..packet_count {
        let header = payload
            .get(pos..pos + 2)
            .ok_or_else(|| "old palette packet truncated".to_string())?;
        slot = slot.saturating_add(usize::from(header[0]));
        let count = if header[1] == 0 { 256 } else { usize::from(header[1]) };
        pos += 2;
        let rgb_bytes = payload
            .get(pos..pos + count * 3)
            .ok_or_else(|| "old palette colors truncated".to_string())?;
        pos += count * 3;
        for i in 0..count {
            if slot + i < palette.len() {
                let mut r = rgb_bytes[i * 3];
                let mut g = rgb_bytes[i * 3 + 1];
                let mut b = rgb_bytes[i * 3 + 2];
                if scale_6bit {
                    r = (u16::from(r.min(63)) * 255 / 63) as u8;
                    g = (u16::from(g.min(63)) * 255 / 63) as u8;
                    b = (u16::from(b.min(63)) * 255 / 63) as u8;
                }
                palette[slot + i] = [r, g, b, 255];
            }
        }
        slot = slot.saturating_add(count);
    }
    Ok(())
}

fn parse_layer_chunk(payload: &[u8], valid_opacity: bool) -> Result<AsepriteLayer, String> {
    if payload.len() < 18 {
        return Err("layer chunk truncated".to_string());
    }
    let flags = read_u16(payload, 0)?;
    let raw_type = read_u16(payload, 2)?;
    let layer_type = match raw_type {
        0 => AsepriteLayerType::Normal,
        1 => AsepriteLayerType::Group,
        2 => AsepriteLayerType::Tilemap,
        other => return Err(format!("unsupported layer type {other}")),
    };
    let child_level = read_u16(payload, 4)?;
    let blend_mode = AsepriteBlendMode::from_raw(read_u16(payload, 10)?);
    let opacity = if valid_opacity { payload[12] } else { 255 };
    let (name, next) = read_string(payload, 16)?;
    let tileset_index = if layer_type == AsepriteLayerType::Tilemap {
        Some(read_u32(payload, next)?)
    } else {
        None
    };
    Ok(AsepriteLayer {
        name,
        visible: (flags & 1) != 0,
        is_background: (flags & 2) != 0,
        layer_type,
        child_level,
        blend_mode,
        opacity,
        tileset_index,
    })
}

fn parse_tileset_chunk(
    payload: &[u8],
    depth: AsepriteColorDepth,
    remaining_budget: &mut usize,
) -> Result<AsepriteTileset, String> {
    if payload.len() < 34 {
        return Err("tileset chunk truncated".to_string());
    }
    let id = read_u32(payload, 0)?;
    let flags = read_u32(payload, 4)?;
    let num_tiles = read_u32(payload, 8)?;
    let tile_width = read_u16(payload, 12)?;
    let tile_height = read_u16(payload, 14)?;
    let (_, mut pos) = read_string(payload, 32)?;
    if (flags & 1) != 0 {
        if (flags & 2) == 0 {
            return Err("external Aseprite tilesets without embedded tile pixels are unsupported".to_string());
        }
        pos = pos
            .checked_add(8)
            .filter(|&p| p <= payload.len())
            .ok_or_else(|| "external tileset link header truncated".to_string())?;
    }
    let pixels = if (flags & 2) != 0 {
        let compressed_len = usize::try_from(read_u32(payload, pos)?)
            .map_err(|_| "tileset compressed length overflows usize".to_string())?;
        pos += 4;
        let compressed = payload
            .get(pos..pos + compressed_len)
            .ok_or_else(|| "tileset compressed payload truncated".to_string())?;
        let expected = usize::from(tile_width)
            .checked_mul(usize::from(tile_height))
            .and_then(|area| area.checked_mul(usize::try_from(num_tiles).ok()?))
            .and_then(|px| px.checked_mul(depth.bytes_per_pixel()))
            .ok_or_else(|| "tileset pixel byte length overflows".to_string())?;
        charge_decode_budget(remaining_budget, expected, "tileset")?;
        decompress_exact(compressed, expected, "tileset")?
    } else {
        Vec::new()
    };
    Ok(AsepriteTileset {
        id,
        tile_width,
        tile_height,
        pixels,
    })
}

fn parse_cel_chunk(
    payload: &[u8],
    depth: AsepriteColorDepth,
    remaining_budget: &mut usize,
) -> Result<AsepriteCel, String> {
    if payload.len() < 16 {
        return Err("cel chunk header truncated".to_string());
    }
    let layer_index = read_u16(payload, 0)?;
    let x = read_i16(payload, 2)?;
    let y = read_i16(payload, 4)?;
    let opacity = payload[6];
    let cel_type = read_u16(payload, 7)?;
    let z_index = read_i16(payload, 9)?;
    let body = &payload[16..];

    let content = match cel_type {
        0 => {
            if body.len() < 4 {
                return Err("raw cel dimensions truncated".to_string());
            }
            let width = read_u16(body, 0)?;
            let height = read_u16(body, 2)?;
            let expected = expected_cel_bytes(width, height, depth, remaining_budget)?;
            let raw = body
                .get(4..4 + expected)
                .ok_or_else(|| format!("raw cel pixel data truncated: expected {expected} bytes"))?;
            let mut data = Vec::new();
            data.try_reserve_exact(expected)
                .map_err(|err| format!("raw cel allocation failed: {err}"))?;
            data.extend_from_slice(raw);
            AsepriteCelContent::Pixels { width, height, data }
        }
        1 => {
            let target_frame = read_u16(body, 0)?;
            AsepriteCelContent::Linked { target_frame }
        }
        2 => {
            if body.len() < 4 {
                return Err("compressed cel dimensions truncated".to_string());
            }
            let width = read_u16(body, 0)?;
            let height = read_u16(body, 2)?;
            let expected = expected_cel_bytes(width, height, depth, remaining_budget)?;
            let data = decompress_exact(&body[4..], expected, "cel")?;
            AsepriteCelContent::Pixels { width, height, data }
        }
        3 => {
            if body.len() < 32 {
                return Err("compressed tilemap cel header truncated".to_string());
            }
            let width_tiles = read_u16(body, 0)?;
            let height_tiles = read_u16(body, 2)?;
            let bits_per_tile = read_u16(body, 4)?;
            if bits_per_tile != 32 {
                return Err(format!("unsupported tilemap cel bits_per_tile {bits_per_tile}"));
            }
            let tile_id_mask = read_u32(body, 6)?;
            let x_flip_mask = read_u32(body, 10)?;
            let y_flip_mask = read_u32(body, 14)?;
            let diag_flip_mask = read_u32(body, 18)?;
            let tile_count = usize::from(width_tiles)
                .checked_mul(usize::from(height_tiles))
                .ok_or_else(|| "tilemap cel tile count overflows".to_string())?;
            let expected = tile_count
                .checked_mul(4)
                .ok_or_else(|| "tilemap cel byte count overflows".to_string())?;
            charge_decode_budget(remaining_budget, expected, "tilemap cel")?;
            let raw = decompress_exact(&body[32..], expected, "tilemap cel")?;
            let mut tiles = Vec::new();
            tiles
                .try_reserve_exact(tile_count)
                .map_err(|err| format!("tilemap cel allocation failed: {err}"))?;
            for chunk in raw.as_chunks::<4>().0 {
                tiles.push(u32::from_le_bytes(*chunk));
            }
            AsepriteCelContent::Tilemap {
                width_tiles,
                height_tiles,
                tile_id_mask,
                x_flip_mask,
                y_flip_mask,
                diag_flip_mask,
                tiles,
            }
        }
        other => return Err(format!("unsupported cel type {other}")),
    };

    Ok(AsepriteCel {
        layer_index,
        x,
        y,
        opacity,
        z_index,
        content,
    })
}

fn charge_decode_budget(remaining_budget: &mut usize, bytes: usize, label: &str) -> Result<(), String> {
    if bytes > *remaining_budget {
        return Err(format!(
            "{label} decoded byte size {bytes} exceeds remaining file decode budget {} \
             (max {MAX_ASEPRITE_DECODED_BYTES})",
            *remaining_budget
        ));
    }
    *remaining_budget -= bytes;
    Ok(())
}

fn expected_cel_bytes(
    width: u16,
    height: u16,
    depth: AsepriteColorDepth,
    remaining_budget: &mut usize,
) -> Result<usize, String> {
    if width > MAX_ASEPRITE_DIMENSION || height > MAX_ASEPRITE_DIMENSION {
        return Err(format!(
            "cel dimensions {width}x{height} exceed {MAX_ASEPRITE_DIMENSION}"
        ));
    }
    let expected = usize::from(width)
        .checked_mul(usize::from(height))
        .and_then(|area| area.checked_mul(depth.bytes_per_pixel()))
        .ok_or_else(|| "cel byte size overflows".to_string())?;
    charge_decode_budget(remaining_budget, expected, "cel")?;
    Ok(expected)
}

fn decompress_exact(compressed: &[u8], expected: usize, label: &str) -> Result<Vec<u8>, String> {
    let limit = (expected as u64) + 1;
    let mut decoder = ZlibDecoder::new(compressed).take(limit);
    let mut out = Vec::new();
    out.try_reserve_exact(expected.saturating_add(1))
        .map_err(|err| format!("{label} buffer allocation failed: {err}"))?;
    decoder
        .read_to_end(&mut out)
        .map_err(|err| format!("failed to decompress {label} zlib stream: {err}"))?;
    if out.len() != expected {
        return Err(format!(
            "decompressed {label} byte length mismatch: expected {expected}, got {}",
            out.len()
        ));
    }
    Ok(out)
}

fn parse_slice_chunk(payload: &[u8], canvas_width: u16, canvas_height: u16) -> Result<AsepriteSlice, String> {
    if payload.len() < 12 {
        return Err("slice chunk header truncated".to_string());
    }
    let key_count =
        usize::try_from(read_u32(payload, 0)?).map_err(|_| "slice key count overflows usize".to_string())?;
    if key_count > MAX_ASEPRITE_FRAMES as usize {
        return Err(format!("slice key count {key_count} exceeds {MAX_ASEPRITE_FRAMES}"));
    }
    let flags = read_u32(payload, 4)?;
    let has_nine_slice = (flags & 1) != 0;
    let has_pivot = (flags & 2) != 0;
    let (name, mut pos) = read_string(payload, 12)?;
    if name.trim().is_empty() {
        return Err("slice name must not be empty".to_string());
    }

    let cw = i64::from(canvas_width);
    let ch = i64::from(canvas_height);
    let mut keys = Vec::with_capacity(key_count);
    for _ in 0..key_count {
        if pos + 20 > payload.len() {
            return Err(format!("slice '{name}' key truncated"));
        }
        let frame_number = read_u32(payload, pos)?;
        let raw_x = read_i32(payload, pos + 4)?;
        let raw_y = read_i32(payload, pos + 8)?;
        let width = read_u32(payload, pos + 12)?;
        let height = read_u32(payload, pos + 16)?;
        if width == 0 || height == 0 {
            return Err(format!("slice '{name}' has zero width or height"));
        }
        let x0 = i64::from(raw_x);
        let y0 = i64::from(raw_y);
        let x1 = x0 + i64::from(width);
        let y1 = y0 + i64::from(height);
        if x0 < 0 || y0 < 0 || x1 > cw || y1 > ch {
            return Err(format!(
                "slice '{name}' key bounds ({raw_x}, {raw_y}, {width}x{height}) \
                 lie outside canvas {canvas_width}x{canvas_height}"
            ));
        }
        pos += 20;
        let nine_slice = if has_nine_slice {
            if pos + 16 > payload.len() {
                return Err(format!("slice '{name}' 9-slice center truncated"));
            }
            let ns = AsepriteNineSlice {
                center_x: read_i32(payload, pos)?,
                center_y: read_i32(payload, pos + 4)?,
                center_width: read_u32(payload, pos + 8)?,
                center_height: read_u32(payload, pos + 12)?,
            };
            pos += 16;
            Some(ns)
        } else {
            None
        };
        let pivot = if has_pivot {
            if pos + 8 > payload.len() {
                return Err(format!("slice '{name}' pivot truncated"));
            }
            let pv = [read_i32(payload, pos)?, read_i32(payload, pos + 4)?];
            pos += 8;
            Some(pv)
        } else {
            None
        };
        keys.push(AsepriteSliceKey {
            frame_number,
            x: raw_x as u32,
            y: raw_y as u32,
            width,
            height,
            nine_slice,
            pivot,
        });
    }
    keys.sort_by_key(|k| k.frame_number);
    Ok(AsepriteSlice { name, keys })
}

fn read_u16(bytes: &[u8], offset: usize) -> Result<u16, String> {
    let slice = bytes
        .get(offset..offset + 2)
        .ok_or_else(|| format!("unexpected EOF reading u16 at offset {offset}"))?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_i16(bytes: &[u8], offset: usize) -> Result<i16, String> {
    let slice = bytes
        .get(offset..offset + 2)
        .ok_or_else(|| format!("unexpected EOF reading i16 at offset {offset}"))?;
    Ok(i16::from_le_bytes([slice[0], slice[1]]))
}

fn read_u32(bytes: &[u8], offset: usize) -> Result<u32, String> {
    let slice = bytes
        .get(offset..offset + 4)
        .ok_or_else(|| format!("unexpected EOF reading u32 at offset {offset}"))?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn read_i32(bytes: &[u8], offset: usize) -> Result<i32, String> {
    let slice = bytes
        .get(offset..offset + 4)
        .ok_or_else(|| format!("unexpected EOF reading i32 at offset {offset}"))?;
    Ok(i32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn read_string(bytes: &[u8], offset: usize) -> Result<(String, usize), String> {
    let len = usize::from(read_u16(bytes, offset)?);
    let start = offset + 2;
    let end = start
        .checked_add(len)
        .filter(|&end| end <= bytes.len())
        .ok_or_else(|| format!("string of length {len} truncated at offset {offset}"))?;
    let text = std::str::from_utf8(&bytes[start..end])
        .map_err(|err| format!("invalid UTF-8 string at offset {offset}: {err}"))?;
    Ok((text.to_string(), end))
}
