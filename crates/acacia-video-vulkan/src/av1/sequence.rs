use super::bitstream::BitReader;
use super::{ParseError, ParseResult};

pub(super) const SELECT_SCREEN_CONTENT_TOOLS: u8 = 2;
pub(super) const SELECT_INTEGER_MV: u8 = 2;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TimingInfo {
    pub(crate) num_units_in_display_tick: u32,
    pub(crate) time_scale: u32,
    pub(crate) equal_picture_interval: bool,
    pub(crate) num_ticks_per_picture_minus_1: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct DecoderModelInfo {
    pub(super) buffer_delay_length: u8,
    pub(super) num_units_in_decoding_tick: u32,
    pub(super) buffer_removal_time_length: u8,
    pub(super) frame_presentation_time_length: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct OperatingPoint {
    pub(super) idc: u16,
    pub(super) level_idx: u8,
    pub(super) tier: bool,
    pub(super) decoder_model_present: bool,
    pub(super) initial_display_delay_minus_1: Option<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ColorConfig {
    pub(crate) bit_depth: u8,
    pub(crate) mono_chrome: bool,
    pub(crate) color_description_present: bool,
    pub(crate) color_primaries: u8,
    pub(crate) transfer_characteristics: u8,
    pub(crate) matrix_coefficients: u8,
    pub(crate) color_range: bool,
    pub(crate) subsampling_x: bool,
    pub(crate) subsampling_y: bool,
    pub(crate) chroma_sample_position: u8,
    pub(crate) separate_uv_delta_q: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SequenceHeader {
    pub(crate) profile: u8,
    pub(crate) still_picture: bool,
    pub(crate) reduced_still_picture_header: bool,
    pub(crate) timing_info: Option<TimingInfo>,
    pub(super) decoder_model_info: Option<DecoderModelInfo>,
    pub(super) initial_display_delay_present: bool,
    pub(super) operating_points: Vec<OperatingPoint>,
    pub(crate) frame_width_bits: u8,
    pub(crate) frame_height_bits: u8,
    pub(crate) max_frame_width: u32,
    pub(crate) max_frame_height: u32,
    pub(super) frame_id_numbers_present: bool,
    pub(super) delta_frame_id_length: u8,
    pub(super) frame_id_length: u8,
    pub(crate) use_128x128_superblock: bool,
    pub(crate) enable_filter_intra: bool,
    pub(crate) enable_intra_edge_filter: bool,
    pub(crate) enable_interintra_compound: bool,
    pub(crate) enable_masked_compound: bool,
    pub(crate) enable_warped_motion: bool,
    pub(crate) enable_dual_filter: bool,
    pub(crate) enable_order_hint: bool,
    pub(crate) enable_jnt_comp: bool,
    pub(crate) enable_ref_frame_mvs: bool,
    pub(super) seq_force_screen_content_tools: u8,
    pub(super) seq_force_integer_mv: u8,
    pub(super) order_hint_bits: u8,
    pub(crate) enable_superres: bool,
    pub(crate) enable_cdef: bool,
    pub(crate) enable_restoration: bool,
    pub(crate) color_config: ColorConfig,
    pub(crate) film_grain_params_present: bool,
}

impl SequenceHeader {
    pub(crate) fn operating_point_level(&self) -> u8 {
        self.operating_points
            .first()
            .expect("the parser always records operating point 0")
            .level_idx
    }
}

/// Parses `sequence_header_obu()` from AV1 specification section 5.5.1.
pub(super) fn parse_sequence_header(payload: &[u8]) -> ParseResult<SequenceHeader> {
    let mut bits = BitReader::new(payload);
    let profile = bits.bits(3, "seq_profile")? as u8;
    let still_picture = bits.bit("still_picture")?;
    let reduced_still_picture_header = bits.bit("reduced_still_picture_header")?;
    if reduced_still_picture_header && !still_picture {
        return Err(ParseError::InvalidField {
            field: "reduced_still_picture_header",
            detail: "reduced headers require still_picture".to_owned(),
        });
    }

    let (timing_info, decoder_model_info, initial_display_delay_present, operating_points) =
        if reduced_still_picture_header {
            let level_idx = bits.bits(5, "seq_level_idx[0]")? as u8;
            (
                None,
                None,
                false,
                vec![OperatingPoint {
                    idc: 0,
                    level_idx,
                    tier: false,
                    decoder_model_present: false,
                    initial_display_delay_minus_1: None,
                }],
            )
        } else {
            parse_operating_points(&mut bits)?
        };

    let frame_width_bits = bits.bits(4, "frame_width_bits_minus_1")? as u8 + 1;
    let frame_height_bits = bits.bits(4, "frame_height_bits_minus_1")? as u8 + 1;
    let max_frame_width = checked_dimension(
        bits.bits(frame_width_bits, "max_frame_width_minus_1")?,
        "max_frame_width_minus_1",
    )?;
    let max_frame_height = checked_dimension(
        bits.bits(frame_height_bits, "max_frame_height_minus_1")?,
        "max_frame_height_minus_1",
    )?;

    let frame_id_numbers_present =
        !reduced_still_picture_header && bits.bit("frame_id_numbers_present_flag")?;
    let (delta_frame_id_length, frame_id_length) = if frame_id_numbers_present {
        let delta = bits.bits(4, "delta_frame_id_length_minus_2")? as u8 + 2;
        let additional = bits.bits(3, "additional_frame_id_length_minus_1")? as u8 + 1;
        let total = delta + additional;
        // AV1 section 5.5.1 constrains idLen to at most 16. Enforce it here
        // before frame parsing uses the value as a shift width.
        if total > 16 {
            return Err(ParseError::InvalidField {
                field: "frame_id_length",
                detail: format!("idLen {total} exceeds 16"),
            });
        }
        (delta, total)
    } else {
        (0, 0)
    };

    let use_128x128_superblock = bits.bit("use_128x128_superblock")?;
    let enable_filter_intra = bits.bit("enable_filter_intra")?;
    let enable_intra_edge_filter = bits.bit("enable_intra_edge_filter")?;
    let (
        enable_interintra_compound,
        enable_masked_compound,
        enable_warped_motion,
        enable_dual_filter,
        enable_order_hint,
        enable_jnt_comp,
        enable_ref_frame_mvs,
        seq_force_screen_content_tools,
        seq_force_integer_mv,
        order_hint_bits,
    ) = if reduced_still_picture_header {
        (
            false,
            false,
            false,
            false,
            false,
            false,
            false,
            SELECT_SCREEN_CONTENT_TOOLS,
            SELECT_INTEGER_MV,
            0,
        )
    } else {
        parse_sequence_tools(&mut bits)?
    };

    let enable_superres = bits.bit("enable_superres")?;
    let enable_cdef = bits.bit("enable_cdef")?;
    let enable_restoration = bits.bit("enable_restoration")?;
    let color_config = parse_color_config(&mut bits, profile)?;
    let film_grain_params_present = bits.bit("film_grain_params_present")?;
    bits.trailing_bits("sequence_header_obu trailing bits")?;
    if bits.bit_position() != payload.len().saturating_mul(8) {
        return Err(ParseError::InvalidField {
            field: "sequence_header_obu trailing bits",
            detail: "bytes remain after obu_trailing_bits".to_owned(),
        });
    }

    if profile != 0
        || color_config.bit_depth != 8
        || color_config.mono_chrome
        || !color_config.subsampling_x
        || !color_config.subsampling_y
    {
        return Err(ParseError::UnsupportedSequence(format!(
            "Vulkan AV1 backend accepts Main-profile 8-bit 4:2:0; stream reports profile {profile}, {}-bit, monochrome {}, subsampling {}:{}",
            color_config.bit_depth,
            color_config.mono_chrome,
            u8::from(color_config.subsampling_x),
            u8::from(color_config.subsampling_y)
        )));
    }

    Ok(SequenceHeader {
        profile,
        still_picture,
        reduced_still_picture_header,
        timing_info,
        decoder_model_info,
        initial_display_delay_present,
        operating_points,
        frame_width_bits,
        frame_height_bits,
        max_frame_width,
        max_frame_height,
        frame_id_numbers_present,
        delta_frame_id_length,
        frame_id_length,
        use_128x128_superblock,
        enable_filter_intra,
        enable_intra_edge_filter,
        enable_interintra_compound,
        enable_masked_compound,
        enable_warped_motion,
        enable_dual_filter,
        enable_order_hint,
        enable_jnt_comp,
        enable_ref_frame_mvs,
        seq_force_screen_content_tools,
        seq_force_integer_mv,
        order_hint_bits,
        enable_superres,
        enable_cdef,
        enable_restoration,
        color_config,
        film_grain_params_present,
    })
}

type OperatingPointFields = (
    Option<TimingInfo>,
    Option<DecoderModelInfo>,
    bool,
    Vec<OperatingPoint>,
);

/// Parses timing and operating points from section 5.5.1 without selecting away
/// data needed by per-frame buffer-removal-time syntax later.
fn parse_operating_points(bits: &mut BitReader<'_>) -> ParseResult<OperatingPointFields> {
    let timing_info = if bits.bit("timing_info_present_flag")? {
        let num_units_in_display_tick = bits.bits(32, "num_units_in_display_tick")?;
        let time_scale = bits.bits(32, "time_scale")?;
        if num_units_in_display_tick == 0 || time_scale == 0 {
            return Err(ParseError::InvalidField {
                field: "timing_info",
                detail: "display tick and time scale must be non-zero".to_owned(),
            });
        }
        let equal_picture_interval = bits.bit("equal_picture_interval")?;
        let num_ticks_per_picture_minus_1 = if equal_picture_interval {
            bits.uvlc("num_ticks_per_picture_minus_1")?
        } else {
            0
        };
        Some(TimingInfo {
            num_units_in_display_tick,
            time_scale,
            equal_picture_interval,
            num_ticks_per_picture_minus_1,
        })
    } else {
        None
    };

    let decoder_model_info = if timing_info.is_some()
        && bits.bit("decoder_model_info_present_flag")?
    {
        Some(DecoderModelInfo {
            buffer_delay_length: bits.bits(5, "buffer_delay_length_minus_1")? as u8 + 1,
            num_units_in_decoding_tick: bits.bits(32, "num_units_in_decoding_tick")?,
            buffer_removal_time_length: bits.bits(5, "buffer_removal_time_length_minus_1")? as u8
                + 1,
            frame_presentation_time_length: bits
                .bits(5, "frame_presentation_time_length_minus_1")?
                as u8
                + 1,
        })
    } else {
        None
    };
    let initial_display_delay_present = bits.bit("initial_display_delay_present_flag")?;
    let count = bits.bits(5, "operating_points_cnt_minus_1")? as usize + 1;
    let mut operating_points = Vec::with_capacity(count);
    for _ in 0..count {
        let idc = bits.bits(12, "operating_point_idc")? as u16;
        let level_idx = bits.bits(5, "seq_level_idx")? as u8;
        let tier = level_idx > 7 && bits.bit("seq_tier")?;
        let decoder_model_present =
            decoder_model_info.is_some() && bits.bit("decoder_model_present_for_this_op")?;
        if decoder_model_present {
            let width = decoder_model_info
                .as_ref()
                .ok_or(ParseError::InvalidField {
                    field: "decoder_model_present_for_this_op",
                    detail: "operating point has no decoder model".to_owned(),
                })?
                .buffer_delay_length;
            bits.bits(width, "decoder_buffer_delay")?;
            bits.bits(width, "encoder_buffer_delay")?;
            bits.bit("low_delay_mode_flag")?;
        }
        let initial_display_delay_minus_1 = if initial_display_delay_present
            && bits.bit("initial_display_delay_present_for_this_op")?
        {
            Some(bits.bits(4, "initial_display_delay_minus_1")? as u8)
        } else {
            None
        };
        operating_points.push(OperatingPoint {
            idc,
            level_idx,
            tier,
            decoder_model_present,
            initial_display_delay_minus_1,
        });
    }
    Ok((
        timing_info,
        decoder_model_info,
        initial_display_delay_present,
        operating_points,
    ))
}

type SequenceTools = (bool, bool, bool, bool, bool, bool, bool, u8, u8, u8);

fn parse_sequence_tools(bits: &mut BitReader<'_>) -> ParseResult<SequenceTools> {
    let enable_interintra_compound = bits.bit("enable_interintra_compound")?;
    let enable_masked_compound = bits.bit("enable_masked_compound")?;
    let enable_warped_motion = bits.bit("enable_warped_motion")?;
    let enable_dual_filter = bits.bit("enable_dual_filter")?;
    let enable_order_hint = bits.bit("enable_order_hint")?;
    let (enable_jnt_comp, enable_ref_frame_mvs) = if enable_order_hint {
        (
            bits.bit("enable_jnt_comp")?,
            bits.bit("enable_ref_frame_mvs")?,
        )
    } else {
        (false, false)
    };
    let seq_force_screen_content_tools = if bits.bit("seq_choose_screen_content_tools")? {
        SELECT_SCREEN_CONTENT_TOOLS
    } else {
        u8::from(bits.bit("seq_force_screen_content_tools")?)
    };
    let seq_force_integer_mv = if seq_force_screen_content_tools > 0 {
        if bits.bit("seq_choose_integer_mv")? {
            SELECT_INTEGER_MV
        } else {
            u8::from(bits.bit("seq_force_integer_mv")?)
        }
    } else {
        SELECT_INTEGER_MV
    };
    let order_hint_bits = if enable_order_hint {
        bits.bits(3, "order_hint_bits_minus_1")? as u8 + 1
    } else {
        0
    };
    Ok((
        enable_interintra_compound,
        enable_masked_compound,
        enable_warped_motion,
        enable_dual_filter,
        enable_order_hint,
        enable_jnt_comp,
        enable_ref_frame_mvs,
        seq_force_screen_content_tools,
        seq_force_integer_mv,
        order_hint_bits,
    ))
}

/// Parses `color_config()` from AV1 specification section 5.5.2.
fn parse_color_config(bits: &mut BitReader<'_>, profile: u8) -> ParseResult<ColorConfig> {
    let high_bitdepth = bits.bit("high_bitdepth")?;
    let twelve_bit = profile == 2 && high_bitdepth && bits.bit("twelve_bit")?;
    let bit_depth = if twelve_bit {
        12
    } else if high_bitdepth {
        10
    } else {
        8
    };
    let mono_chrome = profile != 1 && bits.bit("mono_chrome")?;
    let color_description_present = bits.bit("color_description_present_flag")?;
    let (color_primaries, transfer_characteristics, matrix_coefficients) =
        if color_description_present {
            (
                bits.bits(8, "color_primaries")? as u8,
                bits.bits(8, "transfer_characteristics")? as u8,
                bits.bits(8, "matrix_coefficients")? as u8,
            )
        } else {
            (2, 2, 2)
        };

    let (color_range, subsampling_x, subsampling_y, chroma_sample_position) = if mono_chrome {
        (bits.bit("color_range")?, true, true, 0)
    } else if color_primaries == 1 && transfer_characteristics == 13 && matrix_coefficients == 0 {
        (true, false, false, 0)
    } else {
        let color_range = bits.bit("color_range")?;
        let (subsampling_x, subsampling_y) = match profile {
            0 => (true, true),
            1 => (false, false),
            2 if bit_depth == 12 => {
                let x = bits.bit("subsampling_x")?;
                let y = x && bits.bit("subsampling_y")?;
                (x, y)
            }
            2 => (true, false),
            _ => {
                return Err(ParseError::UnsupportedSequence(format!(
                    "unknown AV1 sequence profile {profile}"
                )));
            }
        };
        let chroma_sample_position = if subsampling_x && subsampling_y {
            bits.bits(2, "chroma_sample_position")? as u8
        } else {
            0
        };
        (
            color_range,
            subsampling_x,
            subsampling_y,
            chroma_sample_position,
        )
    };
    let separate_uv_delta_q = !mono_chrome && bits.bit("separate_uv_delta_q")?;
    Ok(ColorConfig {
        bit_depth,
        mono_chrome,
        color_description_present,
        color_primaries,
        transfer_characteristics,
        matrix_coefficients,
        color_range,
        subsampling_x,
        subsampling_y,
        chroma_sample_position,
        separate_uv_delta_q,
    })
}

fn checked_dimension(value_minus_1: u32, field: &'static str) -> ParseResult<u32> {
    value_minus_1
        .checked_add(1)
        .ok_or(ParseError::InvalidField {
            field,
            detail: "dimension overflows u32".to_owned(),
        })
}
