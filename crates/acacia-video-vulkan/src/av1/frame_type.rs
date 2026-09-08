use super::bitstream::BitReader;
use super::frame::{FrameSize, FrameType};
use super::frame_refs::{parse_frame_size, parse_reference_indices};
use super::reference::ReferenceState;
use super::sequence::SequenceHeader;
use super::ParseResult;

pub(super) struct TypeSpecificFields {
    pub(super) refresh_frame_flags: u8,
    pub(super) reference_frame_indices: [u8; 7],
    pub(super) expected_frame_ids: [u32; 8],
    pub(super) size: FrameSize,
    pub(super) allow_intrabc: bool,
    pub(super) frame_refs_short_signaling: bool,
    pub(super) allow_high_precision_mv: bool,
    pub(super) interpolation_filter: u32,
    pub(super) is_filter_switchable: bool,
    pub(super) is_motion_mode_switchable: bool,
    pub(super) use_ref_frame_mvs: bool,
}

/// Parses the intra/inter branches of `uncompressed_header()` from AV1
/// specification section 5.9.2.
#[allow(clippy::too_many_arguments)]
pub(super) fn parse_type_specific_fields(
    bits: &mut BitReader<'_>,
    sequence: &SequenceHeader,
    references: &mut ReferenceState,
    frame_type: FrameType,
    show_frame: bool,
    error_resilient_mode: bool,
    frame_size_override: bool,
    allow_screen_content_tools: bool,
    force_integer_mv: bool,
    order_hint: u8,
    current_frame_id: u32,
) -> ParseResult<TypeSpecificFields> {
    if frame_type.is_intra() {
        let refresh_frame_flags = if frame_type == FrameType::Key && show_frame {
            0xff
        } else {
            bits.bits(8, "refresh_frame_flags")? as u8
        };
        consume_error_resilient_order_hints(
            bits,
            sequence,
            references,
            frame_type,
            error_resilient_mode,
            refresh_frame_flags,
        )?;
        let size = parse_frame_size(bits, sequence, references, None, frame_size_override)?;
        // Section 5.9.2 keys `allow_intrabc` to coded and upscaled width
        // equality. For very small pictures super-resolution's minimum-width
        // clamp can preserve equality even when `use_superres` is set.
        let allow_intrabc = allow_screen_content_tools
            && size.frame_width == size.upscaled_width
            && bits.bit("allow_intrabc")?;
        return Ok(TypeSpecificFields {
            refresh_frame_flags,
            reference_frame_indices: [0; 7],
            expected_frame_ids: [0; 8],
            size,
            allow_intrabc,
            frame_refs_short_signaling: false,
            allow_high_precision_mv: false,
            interpolation_filter: 0,
            is_filter_switchable: false,
            is_motion_mode_switchable: false,
            use_ref_frame_mvs: false,
        });
    }

    let refresh_frame_flags = if frame_type == FrameType::Switch {
        0xff
    } else {
        bits.bits(8, "refresh_frame_flags")? as u8
    };
    consume_error_resilient_order_hints(
        bits,
        sequence,
        references,
        frame_type,
        error_resilient_mode,
        refresh_frame_flags,
    )?;
    let frame_refs_short_signaling =
        sequence.enable_order_hint && bits.bit("frame_refs_short_signaling")?;
    let (reference_frame_indices, expected_frame_ids) = parse_reference_indices(
        bits,
        sequence,
        references,
        frame_refs_short_signaling,
        order_hint,
        current_frame_id,
    )?;
    let reference_sizes =
        (!error_resilient_mode && frame_size_override).then_some(&reference_frame_indices);
    let size = parse_frame_size(
        bits,
        sequence,
        references,
        reference_sizes,
        frame_size_override,
    )?;
    let allow_high_precision_mv = !force_integer_mv && bits.bit("allow_high_precision_mv")?;
    let is_filter_switchable = bits.bit("is_filter_switchable")?;
    let interpolation_filter = if is_filter_switchable {
        4
    } else {
        bits.bits(2, "interpolation_filter")?
    };
    let is_motion_mode_switchable = bits.bit("is_motion_mode_switchable")?;
    let use_ref_frame_mvs = !error_resilient_mode
        && sequence.enable_ref_frame_mvs
        && sequence.enable_order_hint
        && bits.bit("use_ref_frame_mvs")?;
    Ok(TypeSpecificFields {
        refresh_frame_flags,
        reference_frame_indices,
        expected_frame_ids,
        size,
        allow_intrabc: false,
        frame_refs_short_signaling,
        allow_high_precision_mv,
        interpolation_filter,
        is_filter_switchable,
        is_motion_mode_switchable,
        use_ref_frame_mvs,
    })
}

fn consume_error_resilient_order_hints(
    bits: &mut BitReader<'_>,
    sequence: &SequenceHeader,
    references: &mut ReferenceState,
    frame_type: FrameType,
    error_resilient_mode: bool,
    refresh_frame_flags: u8,
) -> ParseResult<()> {
    if !error_resilient_mode
        || !sequence.enable_order_hint
        || (frame_type.is_intra() && refresh_frame_flags == 0xff)
    {
        return Ok(());
    }
    for slot in 0..8 {
        let signalled = bits.bits(sequence.order_hint_bits, "ref_order_hint")? as u8;
        if references
            .optional(slot as u8)
            .is_some_and(|reference| reference.order_hint != signalled)
        {
            references.invalidate(slot);
        }
    }
    Ok(())
}
