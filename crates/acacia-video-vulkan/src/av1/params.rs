use super::bitstream::BitReader;
use super::sequence::SequenceHeader;
use super::{ParseError, ParseResult};

const DEFAULT_REF_DELTAS: [i8; 8] = [1, 0, 0, 0, -1, 0, -1, -1];
const DEFAULT_MODE_DELTAS: [i8; 2] = [0, 0];
const SEGMENT_FEATURE_BITS: [u8; 8] = [8, 6, 6, 6, 6, 3, 0, 0];
const SEGMENT_FEATURE_SIGNED: [bool; 8] = [true, true, true, true, true, false, false, false];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Quantization {
    pub(crate) base_q_idx: u8,
    pub(crate) delta_q_y_dc: i8,
    pub(crate) delta_q_u_dc: i8,
    pub(crate) delta_q_u_ac: i8,
    pub(crate) delta_q_v_dc: i8,
    pub(crate) delta_q_v_ac: i8,
    pub(crate) using_qmatrix: bool,
    pub(crate) diff_uv_delta: bool,
    pub(crate) qm_y: u8,
    pub(crate) qm_u: u8,
    pub(crate) qm_v: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Segmentation {
    pub(crate) enabled: bool,
    pub(crate) update_map: bool,
    pub(crate) temporal_update: bool,
    pub(crate) update_data: bool,
    pub(crate) feature_enabled: [u8; 8],
    pub(crate) feature_data: [[i16; 8]; 8],
    pub(super) lossless: [bool; 8],
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct DeltaParameters {
    pub(crate) delta_q_present: bool,
    pub(crate) delta_q_res: u8,
    pub(crate) delta_lf_present: bool,
    pub(crate) delta_lf_res: u8,
    pub(crate) delta_lf_multi: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LoopFilter {
    pub(crate) levels: [u8; 4],
    pub(crate) sharpness: u8,
    pub(crate) delta_enabled: bool,
    pub(crate) delta_update: bool,
    pub(crate) update_ref_delta: u8,
    pub(crate) ref_deltas: [i8; 8],
    pub(crate) update_mode_delta: u8,
    pub(crate) mode_deltas: [i8; 2],
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Cdef {
    pub(crate) damping_minus_3: u8,
    pub(crate) bits: u8,
    pub(crate) y_primary_strength: [u8; 8],
    pub(crate) y_secondary_strength: [u8; 8],
    pub(crate) uv_primary_strength: [u8; 8],
    pub(crate) uv_secondary_strength: [u8; 8],
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct LoopRestoration {
    pub(crate) frame_restoration_type: [u32; 3],
    pub(crate) loop_restoration_size: [u16; 3],
}

/// Parses `quantization_params()` from AV1 specification section 5.9.12.
pub(super) fn parse_quantization(
    bits: &mut BitReader<'_>,
    sequence: &SequenceHeader,
) -> ParseResult<Quantization> {
    let base_q_idx = bits.bits(8, "base_q_idx")? as u8;
    let delta_q_y_dc = read_delta_q(bits, "DeltaQYDc")?;
    let (diff_uv_delta, delta_q_u_dc, delta_q_u_ac, delta_q_v_dc, delta_q_v_ac) =
        if sequence.color_config.mono_chrome {
            (false, 0, 0, 0, 0)
        } else {
            let diff_uv_delta =
                sequence.color_config.separate_uv_delta_q && bits.bit("diff_uv_delta")?;
            let delta_q_u_dc = read_delta_q(bits, "DeltaQUDc")?;
            let delta_q_u_ac = read_delta_q(bits, "DeltaQUAc")?;
            let (delta_q_v_dc, delta_q_v_ac) = if diff_uv_delta {
                (
                    read_delta_q(bits, "DeltaQVDc")?,
                    read_delta_q(bits, "DeltaQVAc")?,
                )
            } else {
                (delta_q_u_dc, delta_q_u_ac)
            };
            (
                diff_uv_delta,
                delta_q_u_dc,
                delta_q_u_ac,
                delta_q_v_dc,
                delta_q_v_ac,
            )
        };
    let using_qmatrix = bits.bit("using_qmatrix")?;
    let (qm_y, qm_u, qm_v) = if using_qmatrix {
        let y = bits.bits(4, "qm_y")? as u8;
        let u = bits.bits(4, "qm_u")? as u8;
        let v = if sequence.color_config.separate_uv_delta_q {
            bits.bits(4, "qm_v")? as u8
        } else {
            u
        };
        (y, u, v)
    } else {
        (0, 0, 0)
    };
    Ok(Quantization {
        base_q_idx,
        delta_q_y_dc,
        delta_q_u_dc,
        delta_q_u_ac,
        delta_q_v_dc,
        delta_q_v_ac,
        using_qmatrix,
        diff_uv_delta,
        qm_y,
        qm_u,
        qm_v,
    })
}

/// Parses `segmentation_params()` from AV1 specification section 5.9.14.
pub(super) fn parse_segmentation(
    bits: &mut BitReader<'_>,
    quantization: &Quantization,
    primary_reference: Option<&Segmentation>,
) -> ParseResult<Segmentation> {
    let enabled = bits.bit("segmentation_enabled")?;
    let (update_map, temporal_update, update_data) = if !enabled {
        (false, false, false)
    } else if primary_reference.is_none() {
        (true, false, true)
    } else {
        let update_map = bits.bit("segmentation_update_map")?;
        let temporal_update = update_map && bits.bit("segmentation_temporal_update")?;
        let update_data = bits.bit("segmentation_update_data")?;
        (update_map, temporal_update, update_data)
    };

    let (feature_enabled, feature_data) = if !enabled {
        ([0; 8], [[0; 8]; 8])
    } else if update_data {
        parse_segmentation_features(bits)?
    } else {
        let reference = primary_reference.ok_or(ParseError::MissingPrimaryReference)?;
        (reference.feature_enabled, reference.feature_data)
    };

    let deltas_are_zero = quantization.delta_q_y_dc == 0
        && quantization.delta_q_u_dc == 0
        && quantization.delta_q_u_ac == 0
        && quantization.delta_q_v_dc == 0
        && quantization.delta_q_v_ac == 0;
    let lossless = std::array::from_fn(|segment| {
        let q_delta = if feature_enabled[segment] & 1 != 0 {
            feature_data[segment][0]
        } else {
            0
        };
        (i16::from(quantization.base_q_idx) + q_delta).clamp(0, 255) == 0 && deltas_are_zero
    });

    Ok(Segmentation {
        enabled,
        update_map,
        temporal_update,
        update_data,
        feature_enabled,
        feature_data,
        lossless,
    })
}

fn parse_segmentation_features(bits: &mut BitReader<'_>) -> ParseResult<([u8; 8], [[i16; 8]; 8])> {
    let mut enabled = [0_u8; 8];
    let mut data = [[0_i16; 8]; 8];
    for segment in 0..8 {
        for feature in 0..8 {
            if !bits.bit("feature_enabled")? {
                continue;
            }
            enabled[segment] |= 1 << feature;
            let width = SEGMENT_FEATURE_BITS[feature];
            data[segment][feature] = if width == 0 {
                // SKIP and GLOBALMV carry no feature_value syntax. Their bit
                // in FeatureEnabled is the complete signal; FeatureData stays
                // zero as required by StdVideoAV1Segmentation.
                0
            } else {
                read_segmentation_feature(bits, width, SEGMENT_FEATURE_SIGNED[feature])?
            };
        }
    }
    Ok((enabled, data))
}

fn read_segmentation_feature(
    bits: &mut BitReader<'_>,
    width: u8,
    signed: bool,
) -> ParseResult<i16> {
    // AV1 section 5.9.14 codes signed segment features as an unsigned
    // magnitude followed by a sign bit; it is not a two's-complement `su()`.
    let magnitude = bits.bits(width, "feature_value")? as i16;
    if signed && bits.bit("feature_sign")? {
        Ok(-magnitude)
    } else {
        Ok(magnitude)
    }
}

/// Parses `delta_q_params()` and `delta_lf_params()` from sections 5.9.17-18.
pub(super) fn parse_delta_parameters(
    bits: &mut BitReader<'_>,
    base_q_idx: u8,
    allow_intrabc: bool,
) -> ParseResult<DeltaParameters> {
    let delta_q_present = base_q_idx > 0 && bits.bit("delta_q_present")?;
    let delta_q_res = if delta_q_present {
        bits.bits(2, "delta_q_res")? as u8
    } else {
        0
    };
    let delta_lf_present = delta_q_present && !allow_intrabc && bits.bit("delta_lf_present")?;
    let delta_lf_res = if delta_lf_present {
        bits.bits(2, "delta_lf_res")? as u8
    } else {
        0
    };
    let delta_lf_multi = delta_lf_present && bits.bit("delta_lf_multi")?;
    Ok(DeltaParameters {
        delta_q_present,
        delta_q_res,
        delta_lf_present,
        delta_lf_res,
        delta_lf_multi,
    })
}

/// Parses `loop_filter_params()` from AV1 specification section 5.9.11.
pub(super) fn parse_loop_filter(
    bits: &mut BitReader<'_>,
    sequence: &SequenceHeader,
    coded_lossless: bool,
    allow_intrabc: bool,
    primary_reference: Option<&LoopFilter>,
) -> ParseResult<LoopFilter> {
    if coded_lossless || allow_intrabc {
        return Ok(LoopFilter {
            levels: [0; 4],
            sharpness: 0,
            delta_enabled: true,
            delta_update: false,
            update_ref_delta: 0,
            ref_deltas: DEFAULT_REF_DELTAS,
            update_mode_delta: 0,
            mode_deltas: DEFAULT_MODE_DELTAS,
        });
    }

    let mut levels = [0_u8; 4];
    levels[0] = bits.bits(6, "loop_filter_level[0]")? as u8;
    levels[1] = bits.bits(6, "loop_filter_level[1]")? as u8;
    if !sequence.color_config.mono_chrome && (levels[0] != 0 || levels[1] != 0) {
        levels[2] = bits.bits(6, "loop_filter_level[2]")? as u8;
        levels[3] = bits.bits(6, "loop_filter_level[3]")? as u8;
    }
    let sharpness = bits.bits(3, "loop_filter_sharpness")? as u8;
    let (mut ref_deltas, mut mode_deltas) = primary_reference
        .map_or((DEFAULT_REF_DELTAS, DEFAULT_MODE_DELTAS), |reference| {
            (reference.ref_deltas, reference.mode_deltas)
        });
    let delta_enabled = bits.bit("loop_filter_delta_enabled")?;
    let delta_update = delta_enabled && bits.bit("loop_filter_delta_update")?;
    let mut update_ref_delta = 0_u8;
    let mut update_mode_delta = 0_u8;
    if delta_update {
        for (index, delta) in ref_deltas.iter_mut().enumerate() {
            if bits.bit("update_ref_delta")? {
                update_ref_delta |= 1 << index;
                *delta = bits.signed_bits(7, "loop_filter_ref_delta")? as i8;
            }
        }
        for (index, delta) in mode_deltas.iter_mut().enumerate() {
            if bits.bit("update_mode_delta")? {
                update_mode_delta |= 1 << index;
                *delta = bits.signed_bits(7, "loop_filter_mode_delta")? as i8;
            }
        }
    }
    Ok(LoopFilter {
        levels,
        sharpness,
        delta_enabled,
        delta_update,
        update_ref_delta,
        ref_deltas,
        update_mode_delta,
        mode_deltas,
    })
}

/// Parses `cdef_params()` from AV1 specification section 5.9.19.
pub(super) fn parse_cdef(
    bits: &mut BitReader<'_>,
    sequence: &SequenceHeader,
    coded_lossless: bool,
    allow_intrabc: bool,
) -> ParseResult<Cdef> {
    if coded_lossless || !sequence.enable_cdef || allow_intrabc {
        return Ok(Cdef::default());
    }
    let damping_minus_3 = bits.bits(2, "cdef_damping_minus_3")? as u8;
    let strength_bits = bits.bits(2, "cdef_bits")? as u8;
    let mut cdef = Cdef {
        damping_minus_3,
        bits: strength_bits,
        ..Cdef::default()
    };
    for index in 0..(1_usize << strength_bits) {
        let y = bits.bits(6, "cdef_y_strength")? as u8;
        cdef.y_primary_strength[index] = y >> 2;
        cdef.y_secondary_strength[index] = secondary_strength(y);
        if !sequence.color_config.mono_chrome {
            let uv = bits.bits(6, "cdef_uv_strength")? as u8;
            cdef.uv_primary_strength[index] = uv >> 2;
            cdef.uv_secondary_strength[index] = secondary_strength(uv);
        }
    }
    Ok(cdef)
}

/// Parses `lr_params()` from AV1 specification section 5.9.20.
pub(super) fn parse_loop_restoration(
    bits: &mut BitReader<'_>,
    sequence: &SequenceHeader,
    all_lossless: bool,
    allow_intrabc: bool,
) -> ParseResult<LoopRestoration> {
    if all_lossless || !sequence.enable_restoration || allow_intrabc {
        return Ok(LoopRestoration::default());
    }
    let mut frame_restoration_type = [0_u32; 3];
    frame_restoration_type[0] = read_restoration_type(bits, "lr_type[0]")?;
    if !sequence.color_config.mono_chrome {
        frame_restoration_type[1] = read_restoration_type(bits, "lr_type[1]")?;
        frame_restoration_type[2] = read_restoration_type(bits, "lr_type[2]")?;
    }
    if frame_restoration_type == [0; 3] {
        return Ok(LoopRestoration {
            frame_restoration_type,
            loop_restoration_size: [0; 3],
        });
    }

    let mut unit_size_log2 = 6 + u8::from(sequence.use_128x128_superblock);
    if bits.bit("lr_unit_shift")? {
        unit_size_log2 += 1;
        if !sequence.use_128x128_superblock && bits.bit("lr_unit_extra_shift")? {
            unit_size_log2 += 1;
        }
    }
    let chroma_log2 = if (frame_restoration_type[1] != 0 || frame_restoration_type[2] != 0)
        && sequence.color_config.subsampling_x
        && sequence.color_config.subsampling_y
    {
        unit_size_log2 - u8::from(bits.bit("lr_uv_shift")?)
    } else {
        unit_size_log2
    };
    Ok(LoopRestoration {
        frame_restoration_type,
        loop_restoration_size: [
            u16::from(unit_size_log2 - 5),
            u16::from(chroma_log2 - 5),
            u16::from(chroma_log2 - 5),
        ],
    })
}

fn read_restoration_type(bits: &mut BitReader<'_>, field: &'static str) -> ParseResult<u32> {
    // AV1 section 5.9.20 codes NONE, SWITCHABLE, WIENER, SGRPROJ as 0..=3,
    // while StdVideoAV1FrameRestorationType orders them NONE, WIENER,
    // SGRPROJ, SWITCHABLE. Convert at the parser/driver ABI boundary.
    match bits.bits(2, field)? {
        0 => Ok(0),
        1 => Ok(3),
        2 => Ok(1),
        3 => Ok(2),
        value => Err(ParseError::InvalidField {
            field,
            detail: format!("two-bit restoration type has impossible value {value}"),
        }),
    }
}

fn read_delta_q(bits: &mut BitReader<'_>, field: &'static str) -> ParseResult<i8> {
    if bits.bit(field)? {
        Ok(bits.signed_bits(7, field)? as i8)
    } else {
        Ok(0)
    }
}

fn secondary_strength(combined: u8) -> u8 {
    // VkStdVideoAV1CDEF stores the raw two-bit syntax value. The 3-to-4
    // interpretation belongs to the filtering process, not this ABI field.
    combined & 3
}

#[cfg(test)]
pub(super) fn parse_segmentation_feature_for_test(
    bytes: &[u8],
    width: u8,
    signed: bool,
) -> ParseResult<i16> {
    read_segmentation_feature(&mut BitReader::new(bytes), width, signed)
}

#[cfg(test)]
pub(super) fn parse_segmentation_features_for_test(
    bytes: &[u8],
) -> ParseResult<([u8; 8], [[i16; 8]; 8])> {
    parse_segmentation_features(&mut BitReader::new(bytes))
}

#[cfg(test)]
pub(super) fn cdef_secondary_strength_for_test(combined: u8) -> u8 {
    secondary_strength(combined)
}

#[cfg(test)]
pub(super) fn parse_loop_restoration_for_test(
    bytes: &[u8],
    sequence: &SequenceHeader,
    all_lossless: bool,
    allow_intrabc: bool,
) -> ParseResult<([u32; 3], [u16; 3])> {
    let parsed = parse_loop_restoration(
        &mut BitReader::new(bytes),
        sequence,
        all_lossless,
        allow_intrabc,
    )?;
    Ok((parsed.frame_restoration_type, parsed.loop_restoration_size))
}
