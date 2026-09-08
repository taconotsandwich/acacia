use super::bitstream::BitReader;
use super::sequence::SequenceHeader;
use super::{ParseError, ParseResult};

const MAX_TILE_COLS: u32 = 64;
const MAX_TILE_ROWS: u32 = 64;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TileInfo {
    pub(crate) uniform_spacing: bool,
    pub(crate) cols: u8,
    pub(crate) rows: u8,
    pub(super) log2_cols: u8,
    pub(super) log2_rows: u8,
    pub(crate) context_update_tile_id: u16,
    pub(crate) tile_size_bytes: u8,
    pub(crate) mi_col_starts: Vec<u16>,
    pub(crate) mi_row_starts: Vec<u16>,
    pub(crate) width_in_sbs_minus_1: Vec<u16>,
    pub(crate) height_in_sbs_minus_1: Vec<u16>,
}

impl TileInfo {
    pub(crate) fn tile_count(&self) -> usize {
        usize::from(self.cols) * usize::from(self.rows)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Tile {
    pub(crate) offset: u32,
    pub(crate) size: u32,
    pub(crate) index: u16,
}

#[derive(Debug)]
pub(super) struct TileGroup {
    pub(super) start: u16,
    pub(super) end: u16,
    pub(super) tiles: Vec<Tile>,
}

/// Parses `tile_info()` from AV1 specification section 5.9.3.
pub(super) fn parse_tile_info(
    bits: &mut BitReader<'_>,
    sequence: &SequenceHeader,
    frame_width: u32,
    frame_height: u32,
) -> ParseResult<TileInfo> {
    let uniform_spacing = bits.bit("uniform_tile_spacing_flag")?;
    let sb_size = if sequence.use_128x128_superblock {
        128
    } else {
        64
    };
    let sb_cols = frame_width.div_ceil(sb_size);
    let sb_rows = frame_height.div_ceil(sb_size);
    let max_tile_width_sb = 4096 / sb_size;
    let max_tile_area_sb = (4096 * 2304) / (sb_size * sb_size);
    let min_log2_cols = tile_log2(max_tile_width_sb, sb_cols);
    let max_log2_cols = tile_log2(1, sb_cols.min(MAX_TILE_COLS));
    let max_log2_rows = tile_log2(1, sb_rows.min(MAX_TILE_ROWS));
    let min_log2_tiles = tile_log2(max_tile_area_sb, sb_cols * sb_rows).max(min_log2_cols);

    let (log2_cols, log2_rows, col_starts, row_starts) = if uniform_spacing {
        let mut log2_cols = min_log2_cols;
        while log2_cols < max_log2_cols && bits.bit("increment_tile_cols_log2")? {
            log2_cols += 1;
        }
        let tile_width = (sb_cols + (1 << log2_cols) - 1) >> log2_cols;
        let col_starts = uniform_starts(sb_cols, tile_width);

        let minimum_rows = min_log2_tiles.saturating_sub(log2_cols);
        let mut log2_rows = minimum_rows;
        while log2_rows < max_log2_rows && bits.bit("increment_tile_rows_log2")? {
            log2_rows += 1;
        }
        let tile_height = (sb_rows + (1 << log2_rows) - 1) >> log2_rows;
        let row_starts = uniform_starts(sb_rows, tile_height);
        (log2_cols, log2_rows, col_starts, row_starts)
    } else {
        let mut col_starts = vec![0_u32];
        let mut widest_tile = 0_u32;
        let mut start = 0_u32;
        while start < sb_cols && col_starts.len() <= MAX_TILE_COLS as usize {
            let maximum = (sb_cols - start).min(max_tile_width_sb);
            let width = 1 + bits.ns(maximum, "width_in_sbs_minus_1")?;
            widest_tile = widest_tile.max(width);
            start += width;
            col_starts.push(start);
        }
        if start != sb_cols {
            return Err(ParseError::InvalidField {
                field: "tile_cols",
                detail: "non-uniform tile columns exceed 64".to_owned(),
            });
        }
        let log2_cols = tile_log2(1, (col_starts.len() - 1) as u32);
        let adjusted_area = if min_log2_tiles > 0 {
            max_tile_area_sb >> (min_log2_tiles + 1)
        } else {
            sb_cols * sb_rows
        };
        let max_tile_height = (adjusted_area / widest_tile).max(1);
        let mut row_starts = vec![0_u32];
        let mut start = 0_u32;
        while start < sb_rows && row_starts.len() <= MAX_TILE_ROWS as usize {
            let maximum = (sb_rows - start).min(max_tile_height);
            let height = 1 + bits.ns(maximum, "height_in_sbs_minus_1")?;
            start += height;
            row_starts.push(start);
        }
        if start != sb_rows {
            return Err(ParseError::InvalidField {
                field: "tile_rows",
                detail: "non-uniform tile rows exceed 64".to_owned(),
            });
        }
        let log2_rows = tile_log2(1, (row_starts.len() - 1) as u32);
        (log2_cols, log2_rows, col_starts, row_starts)
    };

    let cols = u8::try_from(col_starts.len() - 1).map_err(|_| ParseError::InvalidField {
        field: "TileCols",
        detail: "tile column count exceeds 255".to_owned(),
    })?;
    let rows = u8::try_from(row_starts.len() - 1).map_err(|_| ParseError::InvalidField {
        field: "TileRows",
        detail: "tile row count exceeds 255".to_owned(),
    })?;
    let (context_update_tile_id, tile_size_bytes) = if log2_cols + log2_rows > 0 {
        let context = bits.bits(log2_cols + log2_rows, "context_update_tile_id")? as u16;
        if usize::from(context) >= usize::from(cols) * usize::from(rows) {
            return Err(ParseError::InvalidField {
                field: "context_update_tile_id",
                detail: format!("tile {context} is outside {cols}x{rows} layout"),
            });
        }
        (context, bits.bits(2, "tile_size_bytes_minus_1")? as u8 + 1)
    } else {
        (0, 0)
    };

    let sb_size_in_mi = sb_size / 4;
    let mi_col_starts = convert_starts(
        &col_starts[..col_starts.len() - 1],
        sb_size_in_mi,
        "MiColStarts",
    )?;
    let mi_row_starts = convert_starts(
        &row_starts[..row_starts.len() - 1],
        sb_size_in_mi,
        "MiRowStarts",
    )?;
    let width_in_sbs_minus_1 = differences_minus_one(&col_starts)?;
    let height_in_sbs_minus_1 = differences_minus_one(&row_starts)?;
    Ok(TileInfo {
        uniform_spacing,
        cols,
        rows,
        log2_cols,
        log2_rows,
        context_update_tile_id,
        tile_size_bytes,
        mi_col_starts,
        mi_row_starts,
        width_in_sbs_minus_1,
        height_in_sbs_minus_1,
    })
}

/// Parses `tile_group_obu()` from AV1 specification section 5.7, preserving
/// byte offsets because the Vulkan command references slices instead of parsing them.
pub(super) fn parse_tile_group(
    payload: &[u8],
    payload_offset: usize,
    initial_byte: usize,
    info: &TileInfo,
) -> ParseResult<TileGroup> {
    let group_payload = payload.get(initial_byte..).ok_or(ParseError::Truncated {
        field: "tile group",
    })?;
    let mut bits = BitReader::new(group_payload);
    let tile_count = info.tile_count();
    let (start, end) = if tile_count > 1 && bits.bit("tile_start_and_end_present_flag")? {
        let width = info.log2_cols + info.log2_rows;
        (
            bits.bits(width, "tg_start")? as u16,
            bits.bits(width, "tg_end")? as u16,
        )
    } else {
        (0, (tile_count - 1) as u16)
    };
    if start > end || usize::from(end) >= tile_count {
        return Err(ParseError::InvalidField {
            field: "tile group range",
            detail: format!("{start}..={end} is outside {tile_count} tiles"),
        });
    }
    // AV1 section 5.7 uses byte_alignment(), whose discarded bits are
    // required to be zero rather than arbitrary padding.
    while !bits.bit_position().is_multiple_of(8) {
        if bits.bit("tile group byte_alignment")? {
            return Err(ParseError::InvalidField {
                field: "tile group byte_alignment",
                detail: "non-zero byte_alignment() padding".to_owned(),
            });
        }
    }
    let mut cursor = initial_byte + bits.byte_position();
    let mut tiles = Vec::with_capacity(usize::from(end - start + 1));
    for index in start..=end {
        let size = if index == end {
            payload.len().saturating_sub(cursor)
        } else {
            let field_width = usize::from(info.tile_size_bytes);
            let field_end = cursor
                .checked_add(field_width)
                .filter(|end| *end <= payload.len())
                .ok_or(ParseError::Truncated {
                    field: "tile_size_minus_1",
                })?;
            let mut size_minus_one = 0_usize;
            for (shift, byte) in payload[cursor..field_end].iter().enumerate() {
                size_minus_one |= usize::from(*byte) << (shift * 8);
            }
            cursor = field_end;
            size_minus_one
                .checked_add(1)
                .ok_or(ParseError::InvalidField {
                    field: "tile_size_minus_1",
                    detail: "tile size overflows usize".to_owned(),
                })?
        };
        let end_offset = cursor
            .checked_add(size)
            .filter(|end| *end <= payload.len())
            .ok_or(ParseError::Truncated { field: "tile data" })?;
        tiles.push(Tile {
            offset: checked_u32(payload_offset + cursor, "tile offset")?,
            size: checked_u32(size, "tile size")?,
            index,
        });
        cursor = end_offset;
    }
    if cursor != payload.len() {
        return Err(ParseError::InvalidField {
            field: "tile group",
            detail: format!("{} bytes remain after tg_end", payload.len() - cursor),
        });
    }
    Ok(TileGroup { start, end, tiles })
}

fn uniform_starts(total: u32, increment: u32) -> Vec<u32> {
    let mut starts = Vec::new();
    let mut start = 0_u32;
    while start < total {
        starts.push(start);
        start += increment;
    }
    starts.push(total);
    starts
}

fn tile_log2(block_size: u32, target: u32) -> u8 {
    let mut log2 = 0_u8;
    while (block_size << log2) < target {
        log2 += 1;
    }
    log2
}

fn convert_starts(starts: &[u32], multiplier: u32, field: &'static str) -> ParseResult<Vec<u16>> {
    starts
        .iter()
        .map(|start| {
            u16::try_from(start * multiplier).map_err(|_| ParseError::InvalidField {
                field,
                detail: "tile start exceeds u16".to_owned(),
            })
        })
        .collect()
}

fn differences_minus_one(starts: &[u32]) -> ParseResult<Vec<u16>> {
    starts
        .windows(2)
        .map(|pair| {
            u16::try_from(pair[1] - pair[0] - 1).map_err(|_| ParseError::InvalidField {
                field: "tile dimensions",
                detail: "tile dimension exceeds u16".to_owned(),
            })
        })
        .collect()
}

fn checked_u32(value: usize, field: &'static str) -> ParseResult<u32> {
    u32::try_from(value).map_err(|_| ParseError::InvalidField {
        field,
        detail: format!("{value} exceeds u32"),
    })
}

#[cfg(test)]
pub(super) fn parse_tile_group_for_test(bytes: &[u8]) -> ParseResult<()> {
    let info = TileInfo {
        uniform_spacing: true,
        cols: 2,
        rows: 1,
        log2_cols: 1,
        log2_rows: 0,
        context_update_tile_id: 0,
        tile_size_bytes: 1,
        mi_col_starts: vec![0, 16],
        mi_row_starts: vec![0],
        width_in_sbs_minus_1: vec![0, 0],
        height_in_sbs_minus_1: vec![0],
    };
    parse_tile_group(bytes, 0, 0, &info).map(|_| ())
}
