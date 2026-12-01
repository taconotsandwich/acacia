use acacia_video::decode::container::obu::{Av1ObuError, parse_obu};

use super::{ParseError, ParseResult};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ObuType {
    SequenceHeader,
    TemporalDelimiter,
    FrameHeader,
    TileGroup,
    Metadata,
    Frame,
    RedundantFrameHeader,
    TileList,
    Padding,
    Reserved(u8),
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Obu<'a> {
    pub(super) kind: ObuType,
    pub(super) temporal_id: u8,
    pub(super) spatial_id: u8,
    pub(super) has_size_field: bool,
    pub(super) offset: usize,
    pub(super) payload: &'a [u8],
    pub(super) payload_offset: usize,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct CodecConfiguration<'a> {
    pub(super) profile: u8,
    pub(super) level_idx_0: u8,
    pub(super) tier_0: bool,
    pub(super) high_bitdepth: bool,
    pub(super) twelve_bit: bool,
    pub(super) monochrome: bool,
    pub(super) chroma_subsampling_x: bool,
    pub(super) chroma_subsampling_y: bool,
    pub(super) chroma_sample_position: u8,
    pub(super) obus: &'a [u8],
}

/// Scans complete OBUs according to AV1 specification section 5.3.1.
pub(super) fn scan_obus(bytes: &[u8]) -> ParseResult<Vec<Obu<'_>>> {
    let mut offset = 0_usize;
    let mut obus = Vec::new();
    while offset < bytes.len() {
        let (parsed, next_offset) = parse_obu(bytes, offset).map_err(|err| match err {
            Av1ObuError::ForbiddenBit { offset } => ParseError::InvalidObu {
                offset,
                detail: "obu_forbidden_bit is set".to_owned(),
            },
            Av1ObuError::ReservedBit { offset } => ParseError::InvalidObu {
                offset,
                detail: "obu_reserved_1bit is set".to_owned(),
            },
            Av1ObuError::TruncatedExtension { .. } => ParseError::Truncated {
                field: "obu_extension_header",
            },
            Av1ObuError::ExtensionReservedBits { offset } => ParseError::InvalidObu {
                offset,
                detail: "extension_header_reserved_3bits is non-zero".to_owned(),
            },
            Av1ObuError::TruncatedSize { .. } => ParseError::Truncated { field: "obu_size" },
            Av1ObuError::Leb128Overflow { offset } => ParseError::InvalidObu {
                offset,
                detail: "obu_size uses more than eight LEB128 bytes".to_owned(),
            },
            Av1ObuError::SizeExceedsHost { offset } => ParseError::InvalidObu {
                offset,
                detail: "obu_size does not fit usize".to_owned(),
            },
            Av1ObuError::PayloadExceedsPacket { offset, payload_len } => ParseError::InvalidObu {
                offset,
                detail: format!("payload length {payload_len} exceeds packet"),
            },
        })?;
        let kind = match parsed.kind {
            1 => ObuType::SequenceHeader,
            2 => ObuType::TemporalDelimiter,
            3 => ObuType::FrameHeader,
            4 => ObuType::TileGroup,
            5 => ObuType::Metadata,
            6 => ObuType::Frame,
            7 => ObuType::RedundantFrameHeader,
            8 => ObuType::TileList,
            15 => ObuType::Padding,
            value => ObuType::Reserved(value),
        };
        obus.push(Obu {
            kind,
            temporal_id: parsed.temporal_id,
            spatial_id: parsed.spatial_id,
            has_size_field: parsed.has_size_field,
            offset: parsed.offset,
            payload: parsed.payload,
            payload_offset: parsed.payload_offset,
        });
        offset = next_offset;
    }
    Ok(obus)
}

/// Parses the AV1CodecConfigurationRecord from ISO/IEC 14496-15 section 2.3.3.
pub(super) fn codec_configuration(configuration: &[u8]) -> ParseResult<CodecConfiguration<'_>> {
    if configuration.len() < 4 {
        return Err(ParseError::InvalidConfiguration(
            "AV1CodecConfigurationRecord is shorter than four bytes".to_owned(),
        ));
    }
    if configuration[0] != 0x81 {
        return Err(ParseError::InvalidConfiguration(format!(
            "expected marker/version byte 0x81, got 0x{:02x}",
            configuration[0]
        )));
    }
    if configuration[3] & 0xE0 != 0 {
        return Err(ParseError::InvalidConfiguration(
            "reserved_3bits are non-zero".to_owned(),
        ));
    }
    let initial_presentation_delay_present = configuration[3] & 0x10 != 0;
    if !initial_presentation_delay_present && configuration[3] & 0x0f != 0 {
        return Err(ParseError::InvalidConfiguration(
            "reserved_4bits are non-zero when initial presentation delay is absent".to_owned(),
        ));
    }
    Ok(CodecConfiguration {
        profile: configuration[1] >> 5,
        level_idx_0: configuration[1] & 0x1f,
        tier_0: configuration[2] & 0x80 != 0,
        high_bitdepth: configuration[2] & 0x40 != 0,
        twelve_bit: configuration[2] & 0x20 != 0,
        monochrome: configuration[2] & 0x10 != 0,
        chroma_subsampling_x: configuration[2] & 0x08 != 0,
        chroma_subsampling_y: configuration[2] & 0x04 != 0,
        chroma_sample_position: configuration[2] & 0x03,
        obus: &configuration[4..],
    })
}
