mod bitstream;
mod frame;
mod frame_refs;
mod frame_type;
mod motion;
mod obu;
mod params;
mod reference;
mod sequence;
mod std_video;
mod tiles;

use std::error::Error;
use std::fmt::{Display, Formatter};

use bitstream::BitReader;
use frame::{parse_frame_header, ParsedHeader};
use obu::{codec_configuration, scan_obus, CodecConfiguration, ObuType};
use reference::ReferenceState;
use sequence::parse_sequence_header;
use tiles::parse_tile_group;

pub(crate) use frame::{FrameType, Picture, ShowExisting};
pub(crate) use reference::{ReferenceSlotError, ReferenceSlots};
pub(crate) use sequence::SequenceHeader;
pub(crate) use std_video::StdPictureInfo;

type ParseResult<T> = Result<T, ParseError>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ParseError {
    Truncated {
        field: &'static str,
    },
    InvalidField {
        field: &'static str,
        detail: String,
    },
    InvalidObu {
        offset: usize,
        detail: String,
    },
    InvalidConfiguration(String),
    UnsupportedSequence(String),
    MissingSequenceHeader,
    MissingPrimaryReference,
    UnfilledReferenceMetadata {
        slot: u8,
    },
    ReferenceFrameIdMismatch {
        slot: u8,
        expected: u32,
        actual: u32,
    },
    UnexpectedTileGroup,
    IncompleteTileSet {
        expected: usize,
        actual: usize,
    },
    OutOfOrderTileGroup {
        expected: u16,
        actual: u16,
    },
    ShowExistingInFrameObu,
}

impl Display for ParseError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Truncated { field } => write!(formatter, "truncated AV1 {field}"),
            Self::InvalidField { field, detail } => {
                write!(formatter, "invalid AV1 {field}: {detail}")
            }
            Self::InvalidObu { offset, detail } => {
                write!(formatter, "invalid AV1 OBU at byte {offset}: {detail}")
            }
            Self::InvalidConfiguration(detail) => {
                write!(formatter, "invalid AV1 codec configuration: {detail}")
            }
            Self::UnsupportedSequence(detail) => {
                write!(formatter, "unsupported AV1 sequence: {detail}")
            }
            Self::MissingSequenceHeader => formatter.write_str(
                "AV1 frame appeared before a sequence header in the configuration or packet",
            ),
            Self::MissingPrimaryReference => {
                formatter.write_str("AV1 frame requires missing primary-reference state")
            }
            Self::UnfilledReferenceMetadata { slot } => {
                write!(
                    formatter,
                    "AV1 frame references unfilled header-state slot {slot}"
                )
            }
            Self::ReferenceFrameIdMismatch {
                slot,
                expected,
                actual,
            } => write!(
                formatter,
                "AV1 reference slot {slot} has frame id {actual}, expected {expected}"
            ),
            Self::UnexpectedTileGroup => {
                formatter.write_str("AV1 tile group appeared without a pending frame header")
            }
            Self::IncompleteTileSet { expected, actual } => write!(
                formatter,
                "AV1 frame ended with {actual} of {expected} tiles"
            ),
            Self::OutOfOrderTileGroup { expected, actual } => write!(
                formatter,
                "AV1 tile group starts at tile {actual}, expected {expected}"
            ),
            Self::ShowExistingInFrameObu => {
                formatter.write_str("AV1 OBU_FRAME illegally carries show_existing_frame")
            }
        }
    }
}

impl Error for ParseError {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ParsedFrame {
    Coded(Box<Picture>),
    ShowExisting(ShowExisting),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ParsedPacket {
    pub(crate) sequence_headers: Vec<SequenceHeader>,
    pub(crate) frames: Vec<ParsedFrame>,
}

#[derive(Default)]
pub(crate) struct Parser {
    sequence: Option<SequenceHeader>,
    references: ReferenceState,
}

impl Parser {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn sequence(&self) -> Option<&SequenceHeader> {
        self.sequence.as_ref()
    }

    /// Parses every configuration OBU and installs the active sequence header.
    pub(crate) fn parse_configuration(
        &mut self,
        configuration: &[u8],
    ) -> ParseResult<Vec<SequenceHeader>> {
        let configuration = codec_configuration(configuration)?;
        let obus = scan_obus(configuration.obus)?;

        // ISO/IEC 14496-15 requires each configOBU to carry its own size. Do
        // every structural and layer check before installing sequence state,
        // so a later bad OBU cannot leave a half-applied configuration.
        for obu in &obus {
            if !obu.has_size_field {
                return Err(ParseError::InvalidConfiguration(format!(
                    "configOBU at byte {} has obu_has_size_field equal to zero",
                    obu.offset
                )));
            }
            require_base_layer(obu)?;
        }

        let mut parsed = Vec::new();
        for obu in obus {
            if obu.kind == ObuType::SequenceHeader {
                let sequence = parse_sequence_header(obu.payload)?;
                validate_configuration_sequence(&configuration, &sequence)?;
                parsed.push(sequence);
            }
        }
        for sequence in &parsed {
            self.install_sequence(sequence.clone());
        }
        Ok(parsed)
    }

    /// Parses all OBUs in one container packet, including multiple hidden or
    /// displayed frames and all tile groups belonging to each coded frame.
    pub(crate) fn parse_packet(&mut self, packet: &[u8]) -> ParseResult<ParsedPacket> {
        let mut parsed = ParsedPacket::default();
        let mut pending: Option<Box<Picture>> = None;
        let obus = scan_obus(packet)?;
        // Preflight all layers before sequence or reference state can mutate.
        // A packet containing a later enhancement-layer OBU is rejected as a
        // whole instead of partially committing its base-layer frames.
        for obu in &obus {
            require_base_layer(obu)?;
        }
        for obu in obus {
            match obu.kind {
                ObuType::SequenceHeader => {
                    finish_pending(&pending)?;
                    let sequence = parse_sequence_header(obu.payload)?;
                    self.install_sequence(sequence.clone());
                    parsed.sequence_headers.push(sequence);
                }
                ObuType::Frame | ObuType::FrameHeader | ObuType::RedundantFrameHeader => {
                    if obu.kind == ObuType::RedundantFrameHeader && pending.is_some() {
                        continue;
                    }
                    finish_pending(&pending)?;
                    let sequence = self
                        .sequence
                        .as_ref()
                        .ok_or(ParseError::MissingSequenceHeader)?;
                    let frame_header_offset =
                        u32::try_from(obu.offset).map_err(|_| ParseError::InvalidField {
                            field: "frameHeaderOffset",
                            detail: format!("{} exceeds u32", obu.offset),
                        })?;
                    match parse_frame_header(
                        obu.payload,
                        frame_header_offset,
                        obu.temporal_id,
                        obu.spatial_id,
                        sequence,
                        &mut self.references,
                    )? {
                        ParsedHeader::ShowExisting(existing) => {
                            if obu.kind == ObuType::Frame {
                                return Err(ParseError::ShowExistingInFrameObu);
                            }
                            validate_header_trailing_bits(obu.payload, existing.header_bits)?;
                            self.commit_show_existing(&existing)?;
                            parsed.frames.push(ParsedFrame::ShowExisting(existing));
                        }
                        ParsedHeader::Picture(mut picture) if obu.kind == ObuType::Frame => {
                            let tile_group_offset = validate_frame_obu_byte_alignment(
                                obu.payload,
                                picture.header_bits,
                            )?;
                            let group = parse_tile_group(
                                obu.payload,
                                obu.payload_offset,
                                tile_group_offset,
                                &picture.tile_info,
                            )?;
                            append_tile_group(&mut picture, group)?;
                            finish_picture(&picture)?;
                            self.commit_picture(&picture);
                            parsed.frames.push(ParsedFrame::Coded(picture));
                        }
                        ParsedHeader::Picture(picture) => {
                            validate_header_trailing_bits(obu.payload, picture.header_bits)?;
                            pending = Some(picture);
                        }
                    }
                }
                ObuType::TileGroup => {
                    let picture = pending.as_mut().ok_or(ParseError::UnexpectedTileGroup)?;
                    let group =
                        parse_tile_group(obu.payload, obu.payload_offset, 0, &picture.tile_info)?;
                    append_tile_group(picture, group)?;
                    if picture.tiles.len() == picture.tile_info.tile_count() {
                        let picture = pending.take().ok_or(ParseError::UnexpectedTileGroup)?;
                        self.commit_picture(&picture);
                        parsed.frames.push(ParsedFrame::Coded(picture));
                    }
                }
                ObuType::TemporalDelimiter => finish_pending(&pending)?,
                ObuType::Metadata | ObuType::TileList | ObuType::Padding | ObuType::Reserved(_) => {
                }
            }
        }
        finish_pending(&pending)?;
        Ok(parsed)
    }

    pub(crate) fn reset(&mut self) {
        self.references.clear();
    }

    fn install_sequence(&mut self, sequence: SequenceHeader) {
        if self
            .sequence
            .as_ref()
            .is_some_and(|active| active != &sequence)
        {
            self.references.clear();
        }
        self.sequence = Some(sequence);
    }

    fn commit_picture(&mut self, picture: &Picture) {
        // AV1 sections 5.9.2 and 7.20 require a displayed key frame to reset
        // reference state before `refresh_frame_flags` stores the new state.
        if picture.frame_type == FrameType::Key && picture.show_frame {
            self.references.clear();
        }
        self.references
            .refresh(picture.refresh_frame_flags, picture.reference_metadata());
    }

    fn commit_show_existing(&mut self, existing: &ShowExisting) -> ParseResult<()> {
        if existing.refresh_frame_flags != 0 {
            // Section 5.9.2 turns show-existing of a key frame into an all-slot
            // refresh using the state loaded from the named reference.
            let mut metadata = self.references.get(existing.slot)?.clone();
            metadata.showable_frame = false;
            self.references
                .refresh(existing.refresh_frame_flags, metadata);
        }
        Ok(())
    }
}

fn validate_configuration_sequence(
    configuration: &CodecConfiguration<'_>,
    sequence: &SequenceHeader,
) -> ParseResult<()> {
    let operating_point = sequence.operating_points.first().ok_or_else(|| {
        ParseError::InvalidConfiguration("sequence has no operating point 0".to_owned())
    })?;
    let sequence_high_bitdepth = sequence.color_config.bit_depth > 8;
    let sequence_twelve_bit = sequence.color_config.bit_depth == 12;
    let checks = [
        (
            configuration.profile == sequence.profile,
            format!(
                "seq_profile {} does not match sequence header {}",
                configuration.profile, sequence.profile
            ),
        ),
        (
            configuration.level_idx_0 == operating_point.level_idx,
            format!(
                "seq_level_idx_0 {} does not match sequence header {}",
                configuration.level_idx_0, operating_point.level_idx
            ),
        ),
        (
            configuration.tier_0 == operating_point.tier,
            format!(
                "seq_tier_0 {} does not match sequence header {}",
                u8::from(configuration.tier_0),
                u8::from(operating_point.tier)
            ),
        ),
        (
            configuration.high_bitdepth == sequence_high_bitdepth,
            format!(
                "high_bitdepth {} does not match sequence header {}",
                u8::from(configuration.high_bitdepth),
                u8::from(sequence_high_bitdepth)
            ),
        ),
        (
            configuration.twelve_bit == sequence_twelve_bit,
            format!(
                "twelve_bit {} does not match sequence header {}",
                u8::from(configuration.twelve_bit),
                u8::from(sequence_twelve_bit)
            ),
        ),
        (
            configuration.monochrome == sequence.color_config.mono_chrome,
            format!(
                "monochrome {} does not match sequence header {}",
                u8::from(configuration.monochrome),
                u8::from(sequence.color_config.mono_chrome)
            ),
        ),
        (
            configuration.chroma_subsampling_x == sequence.color_config.subsampling_x,
            format!(
                "chroma_subsampling_x {} does not match sequence header {}",
                u8::from(configuration.chroma_subsampling_x),
                u8::from(sequence.color_config.subsampling_x)
            ),
        ),
        (
            configuration.chroma_subsampling_y == sequence.color_config.subsampling_y,
            format!(
                "chroma_subsampling_y {} does not match sequence header {}",
                u8::from(configuration.chroma_subsampling_y),
                u8::from(sequence.color_config.subsampling_y)
            ),
        ),
        (
            configuration.chroma_sample_position == sequence.color_config.chroma_sample_position,
            format!(
                "chroma_sample_position {} does not match sequence header {}",
                configuration.chroma_sample_position, sequence.color_config.chroma_sample_position
            ),
        ),
    ];
    if let Some((_, detail)) = checks.into_iter().find(|(matches, _)| !matches) {
        return Err(ParseError::InvalidConfiguration(detail));
    }
    Ok(())
}

fn require_base_layer(obu: &obu::Obu<'_>) -> ParseResult<()> {
    if obu.temporal_id == 0 && obu.spatial_id == 0 {
        return Ok(());
    }
    // AV1 sections 5.3.1 and 6.2.2 use these extension IDs for scalable
    // operating-point selection. One shared parser/DPB state cannot merge
    // layers correctly, so decline explicitly instead of submitting mixed state.
    Err(ParseError::UnsupportedSequence(format!(
        "temporal/spatial scalability is not supported; OBU at byte {} reports temporal_id {} and spatial_id {}",
        obu.offset, obu.temporal_id, obu.spatial_id
    )))
}

fn append_tile_group(picture: &mut Picture, group: tiles::TileGroup) -> ParseResult<()> {
    let expected = picture.tiles.len() as u16;
    if group.start != expected {
        return Err(ParseError::OutOfOrderTileGroup {
            expected,
            actual: group.start,
        });
    }
    if usize::from(group.end) + 1 != usize::from(group.start) + group.tiles.len() {
        return Err(ParseError::InvalidField {
            field: "tile group",
            detail: "tile range and parsed tile count differ".to_owned(),
        });
    }
    picture.tiles.extend(group.tiles);
    if picture.tiles.len() > picture.tile_info.tile_count() {
        return Err(ParseError::InvalidField {
            field: "tile group",
            detail: "more tiles were supplied than the frame layout declares".to_owned(),
        });
    }
    Ok(())
}

fn finish_picture(picture: &Picture) -> ParseResult<()> {
    let expected = picture.tile_info.tile_count();
    let actual = picture.tiles.len();
    if actual != expected {
        return Err(ParseError::IncompleteTileSet { expected, actual });
    }
    Ok(())
}

fn finish_pending(pending: &Option<Box<Picture>>) -> ParseResult<()> {
    if let Some(picture) = pending {
        finish_picture(picture)?;
    }
    Ok(())
}

/// Validates `byte_alignment()` from AV1 specification section 5.3.5. A
/// combined OBU_FRAME has zero padding between its uncompressed header and
/// tile group rather than the `obu_trailing_bits()` used by OBU_FRAME_HEADER.
fn validate_frame_obu_byte_alignment(payload: &[u8], consumed_bits: usize) -> ParseResult<usize> {
    let mut bits = BitReader::at(payload, consumed_bits, "OBU_FRAME byte alignment")?;
    while !bits.bit_position().is_multiple_of(8) {
        if bits.bit("OBU_FRAME byte alignment")? {
            return Err(ParseError::InvalidField {
                field: "OBU_FRAME byte alignment",
                detail: "non-zero byte_alignment() padding".to_owned(),
            });
        }
    }
    Ok(bits.byte_position())
}

fn validate_header_trailing_bits(payload: &[u8], consumed_bits: usize) -> ParseResult<()> {
    let mut bits = BitReader::at(payload, consumed_bits, "frame header trailing bits")?;
    bits.trailing_bits("frame header trailing bits")?;
    if bits.bit_position() != payload.len().saturating_mul(8) {
        return Err(ParseError::InvalidField {
            field: "frame header trailing bits",
            detail: "bytes remain after obu_trailing_bits".to_owned(),
        });
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod test_support {
    use super::sequence::SequenceHeader;
    use super::{bitstream, motion, params, ParseResult};

    pub(crate) fn subexp(bytes: &[u8], n: u32, k: u8) -> ParseResult<(u32, usize)> {
        bitstream::parse_subexp_for_test(bytes, n, k)
    }

    pub(crate) fn signed_subexp(bytes: &[u8], reference: i32, bits: u8) -> ParseResult<i32> {
        bitstream::parse_signed_subexp_for_test(bytes, reference, bits)
    }

    pub(crate) fn segmentation_feature(bytes: &[u8], width: u8, signed: bool) -> ParseResult<i16> {
        params::parse_segmentation_feature_for_test(bytes, width, signed)
    }

    pub(crate) fn segmentation_features(bytes: &[u8]) -> ParseResult<([u8; 8], [[i16; 8]; 8])> {
        params::parse_segmentation_features_for_test(bytes)
    }

    pub(crate) fn cdef_secondary_strength(combined: u8) -> u8 {
        params::cdef_secondary_strength_for_test(combined)
    }

    pub(crate) fn loop_restoration(
        bytes: &[u8],
        sequence: &SequenceHeader,
        all_lossless: bool,
        allow_intrabc: bool,
    ) -> ParseResult<([u32; 3], [u16; 3])> {
        params::parse_loop_restoration_for_test(bytes, sequence, all_lossless, allow_intrabc)
    }

    pub(crate) fn grain_coefficient(bytes: &[u8]) -> ParseResult<i8> {
        motion::parse_grain_coefficient_for_test(bytes)
    }

    pub(crate) fn frame_obu_alignment(bytes: &[u8], consumed_bits: usize) -> ParseResult<usize> {
        super::validate_frame_obu_byte_alignment(bytes, consumed_bits)
    }

    pub(crate) fn tile_group(bytes: &[u8]) -> ParseResult<()> {
        super::tiles::parse_tile_group_for_test(bytes)
    }
}
