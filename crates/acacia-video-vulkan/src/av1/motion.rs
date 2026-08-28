use super::bitstream::BitReader;
use super::sequence::SequenceHeader;
use super::{FrameType, ParseError, ParseResult};

const IDENTITY_MATRIX: [i32; 6] = [0, 0, 1 << 16, 0, 0, 1 << 16];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct GlobalMotion {
    pub(crate) motion_type: [u8; 8],
    pub(crate) params: [[i32; 6]; 8],
}

impl Default for GlobalMotion {
    fn default() -> Self {
        Self {
            motion_type: [0; 8],
            params: [IDENTITY_MATRIX; 8],
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct FilmGrain {
    pub(crate) apply_grain: bool,
    pub(crate) chroma_scaling_from_luma: bool,
    pub(crate) overlap_flag: bool,
    pub(crate) clip_to_restricted_range: bool,
    pub(crate) update_grain: bool,
    pub(crate) grain_scaling_minus_8: u8,
    pub(crate) ar_coeff_lag: u8,
    pub(crate) ar_coeff_shift_minus_6: u8,
    pub(crate) grain_scale_shift: u8,
    pub(crate) grain_seed: u16,
    pub(crate) film_grain_params_ref_idx: u8,
    pub(crate) num_y_points: u8,
    pub(crate) point_y_value: [u8; 14],
    pub(crate) point_y_scaling: [u8; 14],
    pub(crate) num_cb_points: u8,
    pub(crate) point_cb_value: [u8; 10],
    pub(crate) point_cb_scaling: [u8; 10],
    pub(crate) num_cr_points: u8,
    pub(crate) point_cr_value: [u8; 10],
    pub(crate) point_cr_scaling: [u8; 10],
    pub(crate) ar_coeffs_y_plus_128: [i8; 24],
    pub(crate) ar_coeffs_cb_plus_128: [i8; 25],
    pub(crate) ar_coeffs_cr_plus_128: [i8; 25],
    pub(crate) cb_mult: u8,
    pub(crate) cb_luma_mult: u8,
    pub(crate) cb_offset: u16,
    pub(crate) cr_mult: u8,
    pub(crate) cr_luma_mult: u8,
    pub(crate) cr_offset: u16,
}

/// Parses `global_motion_params()` and the section 5.9.24 subexponential
/// coding, retaining the primary-reference predictors required by section 7.10.
pub(super) fn parse_global_motion(
    bits: &mut BitReader<'_>,
    frame_type: FrameType,
    allow_high_precision_mv: bool,
    primary_reference: Option<&GlobalMotion>,
) -> ParseResult<GlobalMotion> {
    let mut motion = GlobalMotion::default();
    if !frame_type.is_inter() {
        return Ok(motion);
    }

    for reference_name in 1..8 {
        let motion_type = if !bits.bit("is_global")? {
            0
        } else if bits.bit("is_rot_zoom")? {
            2
        } else if bits.bit("is_translation")? {
            1
        } else {
            3
        };
        motion.motion_type[reference_name] = motion_type;
        if motion_type == 0 {
            continue;
        }
        let reference =
            primary_reference.map_or(IDENTITY_MATRIX, |global| global.params[reference_name]);
        let matrix = &mut motion.params[reference_name];
        let (translation_bits, translation_shift) = if motion_type >= 2 {
            matrix[2] = (1 << 16)
                + 2 * bits.signed_subexp_with_ref(
                    (reference[2] - (1 << 16)) >> 1,
                    12,
                    "gm_params[2]",
                )?;
            matrix[3] = 2 * bits.signed_subexp_with_ref(reference[3] >> 1, 12, "gm_params[3]")?;
            (12, 10)
        } else {
            (
                9 - u8::from(!allow_high_precision_mv),
                13 + u8::from(!allow_high_precision_mv),
            )
        };
        if motion_type == 3 {
            matrix[4] = 2 * bits.signed_subexp_with_ref(reference[4] >> 1, 12, "gm_params[4]")?;
            matrix[5] = (1 << 16)
                + 2 * bits.signed_subexp_with_ref(
                    (reference[5] - (1 << 16)) >> 1,
                    12,
                    "gm_params[5]",
                )?;
        } else {
            matrix[4] = -matrix[3];
            matrix[5] = matrix[2];
        }
        matrix[0] = bits.signed_subexp_with_ref(
            reference[0] >> translation_shift,
            translation_bits,
            "gm_params[0]",
        )? << translation_shift;
        matrix[1] = bits.signed_subexp_with_ref(
            reference[1] >> translation_shift,
            translation_bits,
            "gm_params[1]",
        )? << translation_shift;
    }
    Ok(motion)
}

/// Parses `film_grain_params()` from AV1 specification section 5.9.30.
pub(super) fn parse_film_grain(
    bits: &mut BitReader<'_>,
    sequence: &SequenceHeader,
    frame_type: FrameType,
    show_frame: bool,
    showable_frame: bool,
    reference_indices: &[u8; 7],
    reference_grain: &[Option<FilmGrain>; 8],
) -> ParseResult<FilmGrain> {
    if !sequence.film_grain_params_present
        || (!show_frame && !showable_frame)
        || !bits.bit("apply_grain")?
    {
        return Ok(FilmGrain::default());
    }
    let grain_seed = bits.bits(16, "grain_seed")? as u16;
    let update_grain = frame_type != FrameType::Inter || bits.bit("update_grain")?;
    if !update_grain {
        let reference_index = bits.bits(3, "film_grain_params_ref_idx")? as u8;
        if !reference_indices.contains(&reference_index) {
            return Err(ParseError::InvalidField {
                field: "film_grain_params_ref_idx",
                detail: format!("slot {reference_index} is not referenced by this frame"),
            });
        }
        let mut grain = reference_grain[usize::from(reference_index)]
            .clone()
            .ok_or(ParseError::UnfilledReferenceMetadata {
                slot: reference_index,
            })?;
        grain.apply_grain = true;
        grain.update_grain = false;
        grain.grain_seed = grain_seed;
        grain.film_grain_params_ref_idx = reference_index;
        return Ok(grain);
    }

    parse_updated_film_grain(bits, sequence, grain_seed)
}

fn parse_updated_film_grain(
    bits: &mut BitReader<'_>,
    sequence: &SequenceHeader,
    grain_seed: u16,
) -> ParseResult<FilmGrain> {
    let mut grain = FilmGrain {
        apply_grain: true,
        update_grain: true,
        grain_seed,
        ..FilmGrain::default()
    };
    grain.num_y_points = bits.bits(4, "num_y_points")? as u8;
    if grain.num_y_points > 14 {
        return Err(ParseError::InvalidField {
            field: "num_y_points",
            detail: format!("{} exceeds 14", grain.num_y_points),
        });
    }
    parse_points(
        bits,
        usize::from(grain.num_y_points),
        &mut grain.point_y_value,
        &mut grain.point_y_scaling,
        "point_y_value",
    )?;
    grain.chroma_scaling_from_luma =
        !sequence.color_config.mono_chrome && bits.bit("chroma_scaling_from_luma")?;

    let suppress_chroma_points = sequence.color_config.mono_chrome
        || grain.chroma_scaling_from_luma
        || (sequence.color_config.subsampling_x
            && sequence.color_config.subsampling_y
            && grain.num_y_points == 0);
    if !suppress_chroma_points {
        grain.num_cb_points = parse_chroma_points(
            bits,
            &mut grain.point_cb_value,
            &mut grain.point_cb_scaling,
            "point_cb_value",
        )?;
        grain.num_cr_points = parse_chroma_points(
            bits,
            &mut grain.point_cr_value,
            &mut grain.point_cr_scaling,
            "point_cr_value",
        )?;
    }
    if sequence.color_config.subsampling_x
        && sequence.color_config.subsampling_y
        && (grain.num_cb_points == 0) != (grain.num_cr_points == 0)
    {
        return Err(ParseError::InvalidField {
            field: "chroma grain points",
            detail: "4:2:0 requires Cb and Cr point sets to be present together".to_owned(),
        });
    }

    grain.grain_scaling_minus_8 = bits.bits(2, "grain_scaling_minus_8")? as u8;
    grain.ar_coeff_lag = bits.bits(2, "ar_coeff_lag")? as u8;
    let luma_positions = usize::from(2 * grain.ar_coeff_lag * (grain.ar_coeff_lag + 1));
    if grain.num_y_points > 0 {
        for coefficient in &mut grain.ar_coeffs_y_plus_128[..luma_positions] {
            *coefficient = read_grain_coefficient(bits, "ar_coeffs_y_plus_128")?;
        }
    }
    let chroma_positions = luma_positions + usize::from(grain.num_y_points > 0);
    if grain.num_cb_points > 0 || grain.chroma_scaling_from_luma {
        for coefficient in &mut grain.ar_coeffs_cb_plus_128[..chroma_positions] {
            *coefficient = read_grain_coefficient(bits, "ar_coeffs_cb_plus_128")?;
        }
    }
    if grain.num_cr_points > 0 || grain.chroma_scaling_from_luma {
        for coefficient in &mut grain.ar_coeffs_cr_plus_128[..chroma_positions] {
            *coefficient = read_grain_coefficient(bits, "ar_coeffs_cr_plus_128")?;
        }
    }
    grain.ar_coeff_shift_minus_6 = bits.bits(2, "ar_coeff_shift_minus_6")? as u8;
    grain.grain_scale_shift = bits.bits(2, "grain_scale_shift")? as u8;
    if grain.num_cb_points > 0 {
        grain.cb_mult = bits.bits(8, "cb_mult")? as u8;
        grain.cb_luma_mult = bits.bits(8, "cb_luma_mult")? as u8;
        grain.cb_offset = bits.bits(9, "cb_offset")? as u16;
    }
    if grain.num_cr_points > 0 {
        grain.cr_mult = bits.bits(8, "cr_mult")? as u8;
        grain.cr_luma_mult = bits.bits(8, "cr_luma_mult")? as u8;
        grain.cr_offset = bits.bits(9, "cr_offset")? as u16;
    }
    grain.overlap_flag = bits.bit("overlap_flag")?;
    grain.clip_to_restricted_range = bits.bit("clip_to_restricted_range")?;
    Ok(grain)
}

fn parse_chroma_points(
    bits: &mut BitReader<'_>,
    values: &mut [u8; 10],
    scaling: &mut [u8; 10],
    field: &'static str,
) -> ParseResult<u8> {
    let count = bits.bits(4, field)? as u8;
    if count > 10 {
        return Err(ParseError::InvalidField {
            field,
            detail: format!("{count} exceeds 10"),
        });
    }
    parse_points(bits, usize::from(count), values, scaling, field)?;
    Ok(count)
}

fn parse_points<const N: usize>(
    bits: &mut BitReader<'_>,
    count: usize,
    values: &mut [u8; N],
    scaling: &mut [u8; N],
    field: &'static str,
) -> ParseResult<()> {
    for index in 0..count {
        values[index] = bits.bits(8, field)? as u8;
        if index > 0 && values[index] <= values[index - 1] {
            return Err(ParseError::InvalidField {
                field,
                detail: "grain point values are not strictly increasing".to_owned(),
            });
        }
        scaling[index] = bits.bits(8, "point_scaling")? as u8;
    }
    Ok(())
}

fn read_grain_coefficient(bits: &mut BitReader<'_>, field: &'static str) -> ParseResult<i8> {
    // StdVideo's `*_plus_128` arrays retain the eight syntax bits verbatim;
    // casting to i8 preserves that bit pattern without applying the bias twice.
    Ok(bits.bits(8, field)? as u8 as i8)
}

#[cfg(test)]
pub(super) fn parse_grain_coefficient_for_test(bytes: &[u8]) -> ParseResult<i8> {
    read_grain_coefficient(&mut BitReader::new(bytes), "test grain coefficient")
}
