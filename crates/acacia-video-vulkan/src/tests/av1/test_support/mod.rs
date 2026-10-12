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
