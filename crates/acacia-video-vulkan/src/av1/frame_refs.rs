use super::bitstream::BitReader;
use super::frame::{FrameSize, FrameType};
use super::reference::ReferenceState;
use super::sequence::SequenceHeader;
use super::{ParseError, ParseResult};

pub(super) fn mark_invalid_frame_ids(
    state: &mut ReferenceState,
    sequence: &SequenceHeader,
    current_frame_id: u32,
) {
    if !sequence.frame_id_numbers_present {
        return;
    }
    let id_modulus = 1_u32 << sequence.frame_id_length;
    let maximum_delta = 1_u32 << sequence.delta_frame_id_length;
    for slot in 0..8 {
        let Some(reference) = state.optional(slot as u8) else {
            continue;
        };
        let reference_id = reference.frame_id;
        let invalid = if current_frame_id > maximum_delta {
            reference_id > current_frame_id || reference_id < current_frame_id - maximum_delta
        } else {
            reference_id > current_frame_id
                && reference_id < id_modulus + current_frame_id - maximum_delta
        };
        if invalid {
            state.invalidate(slot);
        }
    }
}

/// Parses `set_frame_refs()` from AV1 specification section 7.8 when short
/// signaling is used, otherwise the explicit `ref_frame_idx` syntax in 5.9.2.
pub(super) fn parse_reference_indices(
    bits: &mut BitReader<'_>,
    sequence: &SequenceHeader,
    state: &ReferenceState,
    short_signaling: bool,
    order_hint: u8,
    current_frame_id: u32,
) -> ParseResult<([u8; 7], [u32; 8])> {
    let mut indices = [0_u8; 7];
    if short_signaling {
        let last = bits.bits(3, "last_frame_idx")? as u8;
        let golden = bits.bits(3, "gold_frame_idx")? as u8;
        indices = set_frame_refs(sequence, state, order_hint, last, golden)?;
    } else {
        for index in &mut indices {
            *index = bits.bits(3, "ref_frame_idx")? as u8;
        }
    }

    let mut expected_frame_ids = [0_u32; 8];
    for (name, slot) in indices.iter().enumerate() {
        let reference = state.get(*slot)?;
        if sequence.frame_id_numbers_present {
            let delta = bits.bits(sequence.delta_frame_id_length, "delta_frame_id_minus_1")? + 1;
            let modulus = 1_u32 << sequence.frame_id_length;
            let expected = (current_frame_id + modulus - delta) & (modulus - 1);
            // AV1 section 5.9.2 defines expectedFrameId[i] for the seven
            // reference-loop indices. It is not indexed by reference name;
            // element seven remains unused by the syntax and stays zero.
            expected_frame_ids[name] = expected;
            if reference.frame_id != expected {
                return Err(ParseError::ReferenceFrameIdMismatch {
                    slot: *slot,
                    expected,
                    actual: reference.frame_id,
                });
            }
        }
    }
    Ok((indices, expected_frame_ids))
}

fn set_frame_refs(
    sequence: &SequenceHeader,
    state: &ReferenceState,
    order_hint: u8,
    last: u8,
    golden: u8,
) -> ParseResult<[u8; 7]> {
    let mut indices = [u8::MAX; 7];
    indices[0] = last;
    indices[3] = golden;
    let center = 1_i32 << (sequence.order_hint_bits - 1);
    let mut shifted = [0_i32; 8];
    for (slot, value) in shifted.iter_mut().enumerate() {
        *value = center
            + relative_distance(
                state.get(slot as u8)?.order_hint,
                order_hint,
                sequence.order_hint_bits,
            );
    }
    let mut used = [false; 8];
    used[usize::from(last)] = true;
    used[usize::from(golden)] = true;

    indices[6] = find_latest_backward(&shifted, &used, center).unwrap_or(u8::MAX);
    mark_used(&mut used, indices[6]);
    indices[4] = find_earliest_backward(&shifted, &used, center).unwrap_or(u8::MAX);
    mark_used(&mut used, indices[4]);
    indices[5] = find_earliest_backward(&shifted, &used, center).unwrap_or(u8::MAX);
    mark_used(&mut used, indices[5]);

    for index in indices.iter_mut().skip(1) {
        if *index == u8::MAX {
            *index = find_latest_forward(&shifted, &used, center).unwrap_or(u8::MAX);
            mark_used(&mut used, *index);
        }
    }
    let fallback = shifted
        .iter()
        .enumerate()
        .min_by_key(|(_, hint)| **hint)
        .map(|(slot, _)| slot as u8)
        .ok_or(ParseError::InvalidField {
            field: "set_frame_refs",
            detail: "no reference slots exist".to_owned(),
        })?;
    for index in &mut indices {
        if *index == u8::MAX {
            *index = fallback;
        }
    }
    Ok(indices)
}

/// Parses `frame_size()`, `superres_params()`, and `render_size()` from AV1
/// specification sections 5.9.5-7.
pub(super) fn parse_frame_size(
    bits: &mut BitReader<'_>,
    sequence: &SequenceHeader,
    state: &ReferenceState,
    reference_indices: Option<&[u8; 7]>,
    frame_size_override: bool,
) -> ParseResult<FrameSize> {
    if let Some(indices) = reference_indices {
        for slot in indices {
            if bits.bit("found_ref")? {
                let reference = state.get(*slot)?;
                return parse_superres(
                    bits,
                    sequence,
                    reference.upscaled_width,
                    reference.frame_height,
                    reference.render_width,
                    reference.render_height,
                    false,
                );
            }
        }
    }

    let (upscaled_width, frame_height) = if frame_size_override {
        (
            bits.bits(sequence.frame_width_bits, "frame_width_minus_1")? + 1,
            bits.bits(sequence.frame_height_bits, "frame_height_minus_1")? + 1,
        )
    } else {
        (sequence.max_frame_width, sequence.max_frame_height)
    };
    parse_superres(
        bits,
        sequence,
        upscaled_width,
        frame_height,
        upscaled_width,
        frame_height,
        true,
    )
}

fn parse_superres(
    bits: &mut BitReader<'_>,
    sequence: &SequenceHeader,
    upscaled_width: u32,
    frame_height: u32,
    default_render_width: u32,
    default_render_height: u32,
    parse_render_size: bool,
) -> ParseResult<FrameSize> {
    let use_superres = sequence.enable_superres && bits.bit("use_superres")?;
    let superres_denom = if use_superres {
        bits.bits(3, "coded_denom")? as u8 + 9
    } else {
        8
    };
    let frame_width = if use_superres {
        let denominator = u32::from(superres_denom);
        ((upscaled_width * 8 + denominator / 2) / denominator).max(upscaled_width.min(16))
    } else {
        upscaled_width
    };
    let (render_width, render_height, render_and_frame_size_different) =
        if parse_render_size && bits.bit("render_and_frame_size_different")? {
            (
                bits.bits(16, "render_width_minus_1")? + 1,
                bits.bits(16, "render_height_minus_1")? + 1,
                true,
            )
        } else {
            (default_render_width, default_render_height, false)
        };
    Ok(FrameSize {
        upscaled_width,
        frame_width,
        frame_height,
        render_width,
        render_height,
        use_superres,
        superres_denom,
        render_and_frame_size_different,
    })
}

/// Derives `skip_mode_allowed` and parses `skip_mode_present` from sections
/// 6.8.17 and 5.9.21. Returned values use AV1 reference-name numbers 1..=7.
pub(super) fn parse_skip_mode(
    bits: &mut BitReader<'_>,
    sequence: &SequenceHeader,
    state: &ReferenceState,
    frame_type: FrameType,
    reference_select: bool,
    order_hint: u8,
    reference_indices: &[u8; 7],
) -> ParseResult<(bool, [u8; 2])> {
    if !reference_select || !frame_type.is_inter() || !sequence.enable_order_hint {
        return Ok((false, [0; 2]));
    }
    let mut nearest_forward: Option<(usize, i32)> = None;
    let mut nearest_backward: Option<(usize, i32)> = None;
    for (name, slot) in reference_indices.iter().enumerate() {
        let hint = state.get(*slot)?.order_hint;
        let distance = relative_distance(hint, order_hint, sequence.order_hint_bits);
        if distance < 0 && nearest_forward.is_none_or(|(_, prior)| distance > prior) {
            nearest_forward = Some((name, distance));
        } else if distance > 0 && nearest_backward.is_none_or(|(_, prior)| distance < prior) {
            nearest_backward = Some((name, distance));
        }
    }
    let pair =
        if let (Some((forward, _)), Some((backward, _))) = (nearest_forward, nearest_backward) {
            Some((forward, backward))
        } else if let Some((first, first_distance)) = nearest_forward {
            reference_indices
                .iter()
                .enumerate()
                .filter(|(name, _)| *name != first)
                .filter_map(|(name, slot)| {
                    state.get(*slot).ok().map(|reference| {
                        (
                            name,
                            relative_distance(
                                reference.order_hint,
                                order_hint,
                                sequence.order_hint_bits,
                            ),
                        )
                    })
                })
                .filter(|(_, distance)| *distance < first_distance)
                .max_by_key(|(_, distance)| *distance)
                .map(|(second, _)| (first, second))
        } else {
            None
        };
    let Some((first, second)) = pair else {
        return Ok((false, [0; 2]));
    };
    let present = bits.bit("skip_mode_present")?;
    let mut names = [first as u8 + 1, second as u8 + 1];
    names.sort_unstable();
    Ok((present, names))
}

pub(super) fn relative_distance(a: u8, b: u8, order_hint_bits: u8) -> i32 {
    if order_hint_bits == 0 {
        return 0;
    }
    let modulus = 1_i32 << order_hint_bits;
    let mask = modulus - 1;
    let difference = (i32::from(a) - i32::from(b)) & mask;
    let sign = 1_i32 << (order_hint_bits - 1);
    if difference & sign != 0 {
        difference - modulus
    } else {
        difference
    }
}

fn find_latest_backward(shifted: &[i32; 8], used: &[bool; 8], center: i32) -> Option<u8> {
    shifted
        .iter()
        .enumerate()
        .filter(|(slot, hint)| !used[*slot] && **hint >= center)
        .max_by_key(|(_, hint)| **hint)
        .map(|(slot, _)| slot as u8)
}

fn find_earliest_backward(shifted: &[i32; 8], used: &[bool; 8], center: i32) -> Option<u8> {
    shifted
        .iter()
        .enumerate()
        .filter(|(slot, hint)| !used[*slot] && **hint >= center)
        .min_by_key(|(_, hint)| **hint)
        .map(|(slot, _)| slot as u8)
}

fn find_latest_forward(shifted: &[i32; 8], used: &[bool; 8], center: i32) -> Option<u8> {
    shifted
        .iter()
        .enumerate()
        .filter(|(slot, hint)| !used[*slot] && **hint < center)
        .max_by_key(|(_, hint)| **hint)
        .map(|(slot, _)| slot as u8)
}

fn mark_used(used: &mut [bool; 8], slot: u8) {
    if slot != u8::MAX {
        used[usize::from(slot)] = true;
    }
}
