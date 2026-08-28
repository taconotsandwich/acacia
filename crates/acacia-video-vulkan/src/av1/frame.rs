use super::bitstream::BitReader;
use super::frame_refs::{mark_invalid_frame_ids, parse_skip_mode, relative_distance};
use super::frame_type::parse_type_specific_fields;
use super::motion::{parse_film_grain, parse_global_motion, FilmGrain, GlobalMotion};
use super::params::{
    parse_cdef, parse_delta_parameters, parse_loop_filter, parse_loop_restoration,
    parse_quantization, parse_segmentation, Cdef, DeltaParameters, LoopFilter, LoopRestoration,
    Quantization, Segmentation,
};
use super::reference::{ReferenceMetadata, ReferenceState};
use super::sequence::{SequenceHeader, SELECT_INTEGER_MV, SELECT_SCREEN_CONTENT_TOOLS};
use super::tiles::{parse_tile_info, Tile, TileInfo};
use super::{ParseError, ParseResult};

const PRIMARY_REF_NONE: u8 = 7;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum FrameType {
    Key = 0,
    Inter = 1,
    IntraOnly = 2,
    Switch = 3,
}

impl FrameType {
    pub(super) fn from_bits(value: u32) -> ParseResult<Self> {
        match value {
            0 => Ok(Self::Key),
            1 => Ok(Self::Inter),
            2 => Ok(Self::IntraOnly),
            3 => Ok(Self::Switch),
            _ => Err(ParseError::InvalidField {
                field: "frame_type",
                detail: format!("two-bit frame type has impossible value {value}"),
            }),
        }
    }

    pub(super) const fn is_inter(self) -> bool {
        matches!(self, Self::Inter | Self::Switch)
    }

    pub(super) const fn is_intra(self) -> bool {
        matches!(self, Self::Key | Self::IntraOnly)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FrameSize {
    pub(crate) upscaled_width: u32,
    pub(crate) frame_width: u32,
    pub(crate) frame_height: u32,
    pub(crate) render_width: u32,
    pub(crate) render_height: u32,
    pub(crate) use_superres: bool,
    pub(crate) superres_denom: u8,
    pub(crate) render_and_frame_size_different: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ShowExisting {
    pub(crate) slot: u8,
    pub(crate) frame_type: FrameType,
    pub(crate) refresh_frame_flags: u8,
    pub(crate) order_hint: u8,
    pub(crate) frame_id: u32,
    pub(crate) temporal_id: u8,
    pub(crate) spatial_id: u8,
    pub(super) header_bits: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Picture {
    pub(crate) frame_header_offset: u32,
    pub(crate) temporal_id: u8,
    pub(crate) spatial_id: u8,
    pub(crate) frame_type: FrameType,
    pub(crate) show_frame: bool,
    pub(crate) showable_frame: bool,
    pub(crate) error_resilient_mode: bool,
    pub(crate) disable_cdf_update: bool,
    pub(crate) allow_screen_content_tools: bool,
    pub(crate) force_integer_mv: bool,
    pub(crate) current_frame_id: u32,
    pub(crate) frame_size_override: bool,
    pub(crate) order_hint: u8,
    pub(crate) primary_ref_frame: u8,
    pub(crate) buffer_removal_time_present: bool,
    pub(crate) refresh_frame_flags: u8,
    pub(crate) reference_frame_indices: [u8; 7],
    pub(crate) expected_frame_ids: [u32; 8],
    pub(crate) order_hints: [u8; 8],
    pub(crate) ref_frame_sign_bias: u8,
    pub(crate) size: FrameSize,
    pub(crate) allow_intrabc: bool,
    pub(crate) frame_refs_short_signaling: bool,
    pub(crate) allow_high_precision_mv: bool,
    pub(crate) interpolation_filter: u32,
    pub(crate) is_filter_switchable: bool,
    pub(crate) is_motion_mode_switchable: bool,
    pub(crate) use_ref_frame_mvs: bool,
    pub(crate) disable_frame_end_update_cdf: bool,
    pub(crate) tile_info: TileInfo,
    pub(crate) quantization: Quantization,
    pub(crate) segmentation: Segmentation,
    pub(crate) delta_parameters: DeltaParameters,
    pub(crate) loop_filter: LoopFilter,
    pub(crate) cdef: Cdef,
    pub(crate) loop_restoration: LoopRestoration,
    pub(crate) tx_mode: u32,
    pub(crate) reference_select: bool,
    pub(crate) skip_mode_present: bool,
    pub(crate) skip_mode_frame: [u8; 2],
    pub(crate) allow_warped_motion: bool,
    pub(crate) reduced_tx_set: bool,
    pub(crate) global_motion: GlobalMotion,
    pub(crate) film_grain: FilmGrain,
    pub(crate) tiles: Vec<Tile>,
    pub(super) header_bits: usize,
}

impl Picture {
    pub(super) fn reference_metadata(&self) -> ReferenceMetadata {
        ReferenceMetadata {
            frame_type: self.frame_type,
            showable_frame: self.showable_frame,
            frame_id: self.current_frame_id,
            order_hint: self.order_hint,
            upscaled_width: self.size.upscaled_width,
            frame_width: self.size.frame_width,
            frame_height: self.size.frame_height,
            render_width: self.size.render_width,
            render_height: self.size.render_height,
            segmentation: self.segmentation.clone(),
            loop_filter: self.loop_filter.clone(),
            global_motion: self.global_motion.clone(),
            film_grain: self.film_grain.clone(),
            disable_frame_end_update_cdf: self.disable_frame_end_update_cdf,
            order_hints: self.order_hints,
            ref_frame_sign_bias: self.ref_frame_sign_bias,
        }
    }
}

pub(super) enum ParsedHeader {
    Picture(Box<Picture>),
    ShowExisting(ShowExisting),
}

/// Parses `uncompressed_header()` from AV1 specification section 5.9.2. The
/// parser updates only AV1 header state; Vulkan DPB resources remain caller-owned.
pub(super) fn parse_frame_header(
    payload: &[u8],
    frame_header_offset: u32,
    temporal_id: u8,
    spatial_id: u8,
    sequence: &SequenceHeader,
    references: &mut ReferenceState,
) -> ParseResult<ParsedHeader> {
    let mut bits = BitReader::new(payload);
    let show_existing_frame =
        !sequence.reduced_still_picture_header && bits.bit("show_existing_frame")?;
    if show_existing_frame {
        return parse_show_existing(&mut bits, sequence, references, temporal_id, spatial_id);
    }

    let frame_type = if sequence.reduced_still_picture_header {
        FrameType::Key
    } else {
        FrameType::from_bits(bits.bits(2, "frame_type")?)?
    };
    let show_frame = sequence.reduced_still_picture_header || bits.bit("show_frame")?;
    if show_frame {
        consume_frame_presentation_time(&mut bits, sequence)?;
    }
    let showable_frame = if show_frame {
        frame_type != FrameType::Key
    } else {
        bits.bit("showable_frame")?
    };
    let error_resilient_mode = (frame_type == FrameType::Key && show_frame)
        || frame_type == FrameType::Switch
        || sequence.reduced_still_picture_header
        || bits.bit("error_resilient_mode")?;
    let disable_cdf_update = bits.bit("disable_cdf_update")?;
    let allow_screen_content_tools = match sequence.seq_force_screen_content_tools {
        SELECT_SCREEN_CONTENT_TOOLS => bits.bit("allow_screen_content_tools")?,
        value => value != 0,
    };
    let mut force_integer_mv = if allow_screen_content_tools {
        match sequence.seq_force_integer_mv {
            SELECT_INTEGER_MV => bits.bit("force_integer_mv")?,
            value => value != 0,
        }
    } else {
        false
    };
    if frame_type.is_intra() {
        force_integer_mv = true;
    }
    let current_frame_id = if sequence.frame_id_numbers_present {
        bits.bits(sequence.frame_id_length, "current_frame_id")?
    } else {
        0
    };
    mark_invalid_frame_ids(references, sequence, current_frame_id);
    let frame_size_override = if sequence.reduced_still_picture_header {
        false
    } else if frame_type == FrameType::Switch {
        true
    } else {
        bits.bit("frame_size_override_flag")?
    };
    let order_hint = if sequence.enable_order_hint {
        bits.bits(sequence.order_hint_bits, "order_hint")? as u8
    } else {
        0
    };
    let primary_ref_frame = if !error_resilient_mode && frame_type.is_inter() {
        // AV1 section 5.9.2 reserves value 7 for PRIMARY_REF_NONE. It is a
        // valid way for an inter frame to request independent header state.
        bits.bits(3, "primary_ref_frame")? as u8
    } else {
        PRIMARY_REF_NONE
    };
    let buffer_removal_time_present =
        consume_buffer_removal_times(&mut bits, sequence, temporal_id, spatial_id)?;

    let type_fields = parse_type_specific_fields(
        &mut bits,
        sequence,
        references,
        frame_type,
        show_frame,
        error_resilient_mode,
        frame_size_override,
        allow_screen_content_tools,
        force_integer_mv,
        order_hint,
        current_frame_id,
    )?;
    let disable_frame_end_update_cdf = sequence.reduced_still_picture_header
        || disable_cdf_update
        || bits.bit("disable_frame_end_update_cdf")?;
    let tile_info = parse_tile_info(
        &mut bits,
        sequence,
        type_fields.size.frame_width,
        type_fields.size.frame_height,
    )?;
    let quantization = parse_quantization(&mut bits, sequence)?;
    let primary_metadata = if primary_ref_frame == PRIMARY_REF_NONE {
        None
    } else {
        let slot = type_fields.reference_frame_indices[usize::from(primary_ref_frame)];
        Some(references.get(slot)?)
    };
    let segmentation = parse_segmentation(
        &mut bits,
        &quantization,
        primary_metadata.map(|metadata| &metadata.segmentation),
    )?;
    let coded_lossless = segmentation.lossless.iter().all(|lossless| *lossless);
    let delta_parameters = parse_delta_parameters(
        &mut bits,
        quantization.base_q_idx,
        type_fields.allow_intrabc,
    )?;
    let loop_filter = parse_loop_filter(
        &mut bits,
        sequence,
        coded_lossless,
        type_fields.allow_intrabc,
        primary_metadata.map(|metadata| &metadata.loop_filter),
    )?;
    let cdef = parse_cdef(
        &mut bits,
        sequence,
        coded_lossless,
        type_fields.allow_intrabc,
    )?;
    // AV1 section 5.9.2 distinguishes losslessness at coded resolution from
    // losslessness after super-resolution; restoration is disabled only for
    // the latter (`AllLossless`).
    let all_lossless =
        coded_lossless && type_fields.size.frame_width == type_fields.size.upscaled_width;
    let loop_restoration =
        parse_loop_restoration(&mut bits, sequence, all_lossless, type_fields.allow_intrabc)?;
    let tx_mode = if coded_lossless {
        0
    } else if bits.bit("tx_mode_select")? {
        2
    } else {
        1
    };
    let reference_select = frame_type.is_inter() && bits.bit("reference_select")?;
    let (skip_mode_present, skip_mode_frame) = parse_skip_mode(
        &mut bits,
        sequence,
        references,
        frame_type,
        reference_select,
        order_hint,
        &type_fields.reference_frame_indices,
    )?;
    let allow_warped_motion = !error_resilient_mode
        && frame_type.is_inter()
        && sequence.enable_warped_motion
        && bits.bit("allow_warped_motion")?;
    let reduced_tx_set = bits.bit("reduced_tx_set")?;
    let global_motion = parse_global_motion(
        &mut bits,
        frame_type,
        type_fields.allow_high_precision_mv,
        primary_metadata.map(|metadata| &metadata.global_motion),
    )?;
    let film_grain = parse_film_grain(
        &mut bits,
        sequence,
        frame_type,
        show_frame,
        showable_frame,
        &type_fields.reference_frame_indices,
        &references.film_grain_by_slot(),
    )?;
    let (order_hints, ref_frame_sign_bias) = derive_reference_hints(
        sequence,
        references,
        frame_type,
        order_hint,
        &type_fields.reference_frame_indices,
    )?;

    Ok(ParsedHeader::Picture(Box::new(Picture {
        frame_header_offset,
        temporal_id,
        spatial_id,
        frame_type,
        show_frame,
        showable_frame,
        error_resilient_mode,
        disable_cdf_update,
        allow_screen_content_tools,
        force_integer_mv,
        current_frame_id,
        frame_size_override,
        order_hint,
        primary_ref_frame,
        buffer_removal_time_present,
        refresh_frame_flags: type_fields.refresh_frame_flags,
        reference_frame_indices: type_fields.reference_frame_indices,
        expected_frame_ids: type_fields.expected_frame_ids,
        order_hints,
        ref_frame_sign_bias,
        size: type_fields.size,
        allow_intrabc: type_fields.allow_intrabc,
        frame_refs_short_signaling: type_fields.frame_refs_short_signaling,
        allow_high_precision_mv: type_fields.allow_high_precision_mv,
        interpolation_filter: type_fields.interpolation_filter,
        is_filter_switchable: type_fields.is_filter_switchable,
        is_motion_mode_switchable: type_fields.is_motion_mode_switchable,
        use_ref_frame_mvs: type_fields.use_ref_frame_mvs,
        disable_frame_end_update_cdf,
        tile_info,
        quantization,
        segmentation,
        delta_parameters,
        loop_filter,
        cdef,
        loop_restoration,
        tx_mode,
        reference_select,
        skip_mode_present,
        skip_mode_frame,
        allow_warped_motion,
        reduced_tx_set,
        global_motion,
        film_grain,
        tiles: Vec::new(),
        header_bits: bits.bit_position(),
    })))
}

fn parse_show_existing(
    bits: &mut BitReader<'_>,
    sequence: &SequenceHeader,
    references: &ReferenceState,
    temporal_id: u8,
    spatial_id: u8,
) -> ParseResult<ParsedHeader> {
    let slot = bits.bits(3, "frame_to_show_map_idx")? as u8;
    consume_frame_presentation_time(bits, sequence)?;
    let display_frame_id = if sequence.frame_id_numbers_present {
        Some(bits.bits(sequence.frame_id_length, "display_frame_id")?)
    } else {
        None
    };
    let reference = references.get(slot)?;
    if !reference.showable_frame {
        return Err(ParseError::InvalidField {
            field: "frame_to_show_map_idx",
            detail: format!("slot {slot} does not contain a showable frame"),
        });
    }
    if let Some(display_frame_id) = display_frame_id {
        if display_frame_id != reference.frame_id {
            return Err(ParseError::ReferenceFrameIdMismatch {
                slot,
                expected: display_frame_id,
                actual: reference.frame_id,
            });
        }
    }
    Ok(ParsedHeader::ShowExisting(ShowExisting {
        slot,
        frame_type: reference.frame_type,
        refresh_frame_flags: if reference.frame_type == FrameType::Key {
            0xff
        } else {
            0
        },
        order_hint: reference.order_hint,
        frame_id: reference.frame_id,
        temporal_id,
        spatial_id,
        header_bits: bits.bit_position(),
    }))
}

fn derive_reference_hints(
    sequence: &SequenceHeader,
    references: &ReferenceState,
    frame_type: FrameType,
    order_hint: u8,
    indices: &[u8; 7],
) -> ParseResult<([u8; 8], u8)> {
    let mut hints = [0_u8; 8];
    let mut sign_bias = 0_u8;
    if !frame_type.is_inter() {
        return Ok((hints, 0));
    }
    for (name, slot) in indices.iter().enumerate() {
        if let Some(reference) = references.optional(*slot) {
            hints[name + 1] = reference.order_hint;
            if relative_distance(reference.order_hint, order_hint, sequence.order_hint_bits) > 0 {
                sign_bias |= 1 << (name + 1);
            }
        } else {
            return Err(ParseError::UnfilledReferenceMetadata { slot: *slot });
        }
    }
    Ok((hints, sign_bias))
}

fn consume_frame_presentation_time(
    bits: &mut BitReader<'_>,
    sequence: &SequenceHeader,
) -> ParseResult<()> {
    if let (Some(timing), Some(model)) = (&sequence.timing_info, &sequence.decoder_model_info) {
        if !timing.equal_picture_interval {
            bits.bits(
                model.frame_presentation_time_length,
                "frame_presentation_time",
            )?;
        }
    }
    Ok(())
}

fn consume_buffer_removal_times(
    bits: &mut BitReader<'_>,
    sequence: &SequenceHeader,
    temporal_id: u8,
    spatial_id: u8,
) -> ParseResult<bool> {
    let Some(model) = &sequence.decoder_model_info else {
        return Ok(false);
    };
    let present = bits.bit("buffer_removal_time_present_flag")?;
    if !present {
        return Ok(false);
    }
    for operating_point in &sequence.operating_points {
        let in_temporal_layer = operating_point.idc & (1 << temporal_id) != 0;
        let in_spatial_layer = operating_point.idc & (1 << (spatial_id + 8)) != 0;
        if operating_point.decoder_model_present
            && (operating_point.idc == 0 || (in_temporal_layer && in_spatial_layer))
        {
            bits.bits(model.buffer_removal_time_length, "buffer_removal_time")?;
        }
    }
    Ok(true)
}
