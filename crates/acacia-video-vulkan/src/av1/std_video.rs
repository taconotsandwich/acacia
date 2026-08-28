use ash::vk::native as vk;

use super::frame::Picture;
use super::sequence::SequenceHeader;
use super::{ParseError, ParseResult};

/// Owns every pointee referenced by a Vulkan standard sequence header.
pub(crate) struct StdSequenceHeader {
    header: vk::StdVideoAV1SequenceHeader,
    _color_config: Box<vk::StdVideoAV1ColorConfig>,
    _timing_info: Option<Box<vk::StdVideoAV1TimingInfo>>,
}

impl StdSequenceHeader {
    pub(crate) fn header(&self) -> &vk::StdVideoAV1SequenceHeader {
        &self.header
    }
}

impl SequenceHeader {
    pub(crate) fn std_header(&self) -> ParseResult<StdSequenceHeader> {
        let color_flags = vk::StdVideoAV1ColorConfigFlags {
            _bitfield_align_1: [],
            _bitfield_1: vk::StdVideoAV1ColorConfigFlags::new_bitfield_1(
                u32::from(self.color_config.mono_chrome),
                u32::from(self.color_config.color_range),
                u32::from(self.color_config.separate_uv_delta_q),
                u32::from(self.color_config.color_description_present),
                0,
            ),
        };
        let color_config = Box::new(vk::StdVideoAV1ColorConfig {
            flags: color_flags,
            BitDepth: self.color_config.bit_depth,
            subsampling_x: u8::from(self.color_config.subsampling_x),
            subsampling_y: u8::from(self.color_config.subsampling_y),
            reserved1: 0,
            color_primaries: u32::from(self.color_config.color_primaries),
            transfer_characteristics: u32::from(self.color_config.transfer_characteristics),
            matrix_coefficients: u32::from(self.color_config.matrix_coefficients),
            chroma_sample_position: u32::from(self.color_config.chroma_sample_position),
        });
        let timing_info = self.timing_info.as_ref().map(|timing| {
            Box::new(vk::StdVideoAV1TimingInfo {
                flags: vk::StdVideoAV1TimingInfoFlags {
                    _bitfield_align_1: [],
                    _bitfield_1: vk::StdVideoAV1TimingInfoFlags::new_bitfield_1(
                        u32::from(timing.equal_picture_interval),
                        0,
                    ),
                },
                num_units_in_display_tick: timing.num_units_in_display_tick,
                time_scale: timing.time_scale,
                num_ticks_per_picture_minus_1: timing.num_ticks_per_picture_minus_1,
            })
        });
        let flags = vk::StdVideoAV1SequenceHeaderFlags {
            _bitfield_align_1: [],
            _bitfield_1: vk::StdVideoAV1SequenceHeaderFlags::new_bitfield_1(
                u32::from(self.still_picture),
                u32::from(self.reduced_still_picture_header),
                u32::from(self.use_128x128_superblock),
                u32::from(self.enable_filter_intra),
                u32::from(self.enable_intra_edge_filter),
                u32::from(self.enable_interintra_compound),
                u32::from(self.enable_masked_compound),
                u32::from(self.enable_warped_motion),
                u32::from(self.enable_dual_filter),
                u32::from(self.enable_order_hint),
                u32::from(self.enable_jnt_comp),
                u32::from(self.enable_ref_frame_mvs),
                u32::from(self.frame_id_numbers_present),
                u32::from(self.enable_superres),
                u32::from(self.enable_cdef),
                u32::from(self.enable_restoration),
                u32::from(self.film_grain_params_present),
                u32::from(self.timing_info.is_some()),
                u32::from(self.initial_display_delay_present),
                0,
            ),
        };
        let max_frame_width_minus_1 =
            u16::try_from(self.max_frame_width - 1).map_err(|_| ParseError::InvalidField {
                field: "max_frame_width_minus_1",
                detail: format!(
                    "{} cannot be represented in StdVideo",
                    self.max_frame_width - 1
                ),
            })?;
        let max_frame_height_minus_1 =
            u16::try_from(self.max_frame_height - 1).map_err(|_| ParseError::InvalidField {
                field: "max_frame_height_minus_1",
                detail: format!(
                    "{} cannot be represented in StdVideo",
                    self.max_frame_height - 1
                ),
            })?;
        let header = vk::StdVideoAV1SequenceHeader {
            flags,
            seq_profile: u32::from(self.profile),
            frame_width_bits_minus_1: self.frame_width_bits - 1,
            frame_height_bits_minus_1: self.frame_height_bits - 1,
            max_frame_width_minus_1,
            max_frame_height_minus_1,
            delta_frame_id_length_minus_2: self.delta_frame_id_length.saturating_sub(2),
            additional_frame_id_length_minus_1: self
                .frame_id_length
                .saturating_sub(self.delta_frame_id_length)
                .saturating_sub(1),
            order_hint_bits_minus_1: self.order_hint_bits.saturating_sub(1),
            seq_force_integer_mv: self.seq_force_integer_mv,
            seq_force_screen_content_tools: self.seq_force_screen_content_tools,
            reserved1: [0; 5],
            pColorConfig: color_config.as_ref(),
            pTimingInfo: timing_info
                .as_deref()
                .map_or(std::ptr::null(), |timing| timing),
        };
        Ok(StdSequenceHeader {
            header,
            _color_config: color_config,
            _timing_info: timing_info,
        })
    }
}

/// Owns a standard AV1 picture header and every subordinate structure and
/// pointer array it references. Moving this wrapper does not move its Boxes or
/// Vec allocations, so pointers remain stable through command recording.
pub(crate) struct StdPictureInfo {
    picture_info: vk::StdVideoDecodeAV1PictureInfo,
    reference_info: vk::StdVideoDecodeAV1ReferenceInfo,
    tile_offsets: Vec<u32>,
    tile_sizes: Vec<u32>,
    _mi_col_starts: Vec<u16>,
    _mi_row_starts: Vec<u16>,
    _width_in_sbs_minus_1: Vec<u16>,
    _height_in_sbs_minus_1: Vec<u16>,
    _tile_info: Box<vk::StdVideoAV1TileInfo>,
    _quantization: Box<vk::StdVideoAV1Quantization>,
    _segmentation: Box<vk::StdVideoAV1Segmentation>,
    _loop_filter: Box<vk::StdVideoAV1LoopFilter>,
    _cdef: Box<vk::StdVideoAV1CDEF>,
    _loop_restoration: Box<vk::StdVideoAV1LoopRestoration>,
    _global_motion: Box<vk::StdVideoAV1GlobalMotion>,
    _film_grain: Box<vk::StdVideoAV1FilmGrain>,
}

impl StdPictureInfo {
    pub(crate) fn picture_info(&self) -> &vk::StdVideoDecodeAV1PictureInfo {
        &self.picture_info
    }

    pub(crate) fn reference_info(&self) -> &vk::StdVideoDecodeAV1ReferenceInfo {
        &self.reference_info
    }

    pub(crate) fn tile_offsets(&self) -> &[u32] {
        &self.tile_offsets
    }

    pub(crate) fn tile_sizes(&self) -> &[u32] {
        &self.tile_sizes
    }
}

impl Picture {
    pub(crate) fn std_picture_info(&self) -> StdPictureInfo {
        let mi_col_starts = self.tile_info.mi_col_starts.clone();
        let mi_row_starts = self.tile_info.mi_row_starts.clone();
        let width_in_sbs_minus_1 = self.tile_info.width_in_sbs_minus_1.clone();
        let height_in_sbs_minus_1 = self.tile_info.height_in_sbs_minus_1.clone();
        let tile_info = Box::new(vk::StdVideoAV1TileInfo {
            flags: vk::StdVideoAV1TileInfoFlags {
                _bitfield_align_1: [],
                _bitfield_1: vk::StdVideoAV1TileInfoFlags::new_bitfield_1(
                    u32::from(self.tile_info.uniform_spacing),
                    0,
                ),
            },
            TileCols: self.tile_info.cols,
            TileRows: self.tile_info.rows,
            context_update_tile_id: self.tile_info.context_update_tile_id,
            tile_size_bytes_minus_1: self.tile_info.tile_size_bytes.saturating_sub(1),
            reserved1: [0; 7],
            pMiColStarts: mi_col_starts.as_ptr(),
            pMiRowStarts: mi_row_starts.as_ptr(),
            pWidthInSbsMinus1: width_in_sbs_minus_1.as_ptr(),
            pHeightInSbsMinus1: height_in_sbs_minus_1.as_ptr(),
        });
        let quantization = Box::new(vk::StdVideoAV1Quantization {
            flags: vk::StdVideoAV1QuantizationFlags {
                _bitfield_align_1: [],
                _bitfield_1: vk::StdVideoAV1QuantizationFlags::new_bitfield_1(
                    u32::from(self.quantization.using_qmatrix),
                    u32::from(self.quantization.diff_uv_delta),
                    0,
                ),
            },
            base_q_idx: self.quantization.base_q_idx,
            DeltaQYDc: self.quantization.delta_q_y_dc,
            DeltaQUDc: self.quantization.delta_q_u_dc,
            DeltaQUAc: self.quantization.delta_q_u_ac,
            DeltaQVDc: self.quantization.delta_q_v_dc,
            DeltaQVAc: self.quantization.delta_q_v_ac,
            qm_y: self.quantization.qm_y,
            qm_u: self.quantization.qm_u,
            qm_v: self.quantization.qm_v,
        });
        let segmentation = Box::new(vk::StdVideoAV1Segmentation {
            FeatureEnabled: self.segmentation.feature_enabled,
            FeatureData: self.segmentation.feature_data,
        });
        let loop_filter = Box::new(vk::StdVideoAV1LoopFilter {
            flags: vk::StdVideoAV1LoopFilterFlags {
                _bitfield_align_1: [],
                _bitfield_1: vk::StdVideoAV1LoopFilterFlags::new_bitfield_1(
                    u32::from(self.loop_filter.delta_enabled),
                    u32::from(self.loop_filter.delta_update),
                    0,
                ),
            },
            loop_filter_level: self.loop_filter.levels,
            loop_filter_sharpness: self.loop_filter.sharpness,
            update_ref_delta: self.loop_filter.update_ref_delta,
            loop_filter_ref_deltas: self.loop_filter.ref_deltas,
            update_mode_delta: self.loop_filter.update_mode_delta,
            loop_filter_mode_deltas: self.loop_filter.mode_deltas,
        });
        let cdef = Box::new(vk::StdVideoAV1CDEF {
            cdef_damping_minus_3: self.cdef.damping_minus_3,
            cdef_bits: self.cdef.bits,
            cdef_y_pri_strength: self.cdef.y_primary_strength,
            cdef_y_sec_strength: self.cdef.y_secondary_strength,
            cdef_uv_pri_strength: self.cdef.uv_primary_strength,
            cdef_uv_sec_strength: self.cdef.uv_secondary_strength,
        });
        let loop_restoration = Box::new(vk::StdVideoAV1LoopRestoration {
            FrameRestorationType: self.loop_restoration.frame_restoration_type,
            LoopRestorationSize: self.loop_restoration.loop_restoration_size,
        });
        let global_motion = Box::new(vk::StdVideoAV1GlobalMotion {
            GmType: self.global_motion.motion_type,
            gm_params: self.global_motion.params,
        });
        let film_grain = Box::new(std_film_grain(self));
        let film_grain_pointer = if self.film_grain.apply_grain {
            film_grain.as_ref() as *const _
        } else {
            std::ptr::null()
        };
        let picture_info = vk::StdVideoDecodeAV1PictureInfo {
            flags: picture_flags(self),
            frame_type: self.frame_type as u32,
            current_frame_id: self.current_frame_id,
            OrderHint: self.order_hint,
            primary_ref_frame: self.primary_ref_frame,
            refresh_frame_flags: self.refresh_frame_flags,
            reserved1: 0,
            interpolation_filter: self.interpolation_filter,
            TxMode: self.tx_mode,
            delta_q_res: self.delta_parameters.delta_q_res,
            delta_lf_res: self.delta_parameters.delta_lf_res,
            SkipModeFrame: self.skip_mode_frame,
            coded_denom: self.size.superres_denom.saturating_sub(9),
            reserved2: [0; 3],
            OrderHints: self.order_hints,
            expectedFrameId: self.expected_frame_ids,
            pTileInfo: tile_info.as_ref(),
            pQuantization: quantization.as_ref(),
            pSegmentation: segmentation.as_ref(),
            pLoopFilter: loop_filter.as_ref(),
            pCDEF: cdef.as_ref(),
            pLoopRestoration: loop_restoration.as_ref(),
            pGlobalMotion: global_motion.as_ref(),
            pFilmGrain: film_grain_pointer,
        };
        let reference_info = vk::StdVideoDecodeAV1ReferenceInfo {
            flags: vk::StdVideoDecodeAV1ReferenceInfoFlags {
                _bitfield_align_1: [],
                _bitfield_1: vk::StdVideoDecodeAV1ReferenceInfoFlags::new_bitfield_1(
                    u32::from(self.disable_frame_end_update_cdf),
                    u32::from(self.segmentation.enabled),
                    0,
                ),
            },
            frame_type: self.frame_type as u8,
            RefFrameSignBias: self.ref_frame_sign_bias,
            OrderHint: self.order_hint,
            SavedOrderHints: self.order_hints,
        };
        StdPictureInfo {
            picture_info,
            reference_info,
            tile_offsets: self.tiles.iter().map(|tile| tile.offset).collect(),
            tile_sizes: self.tiles.iter().map(|tile| tile.size).collect(),
            _mi_col_starts: mi_col_starts,
            _mi_row_starts: mi_row_starts,
            _width_in_sbs_minus_1: width_in_sbs_minus_1,
            _height_in_sbs_minus_1: height_in_sbs_minus_1,
            _tile_info: tile_info,
            _quantization: quantization,
            _segmentation: segmentation,
            _loop_filter: loop_filter,
            _cdef: cdef,
            _loop_restoration: loop_restoration,
            _global_motion: global_motion,
            _film_grain: film_grain,
        }
    }
}

fn picture_flags(picture: &Picture) -> vk::StdVideoDecodeAV1PictureInfoFlags {
    vk::StdVideoDecodeAV1PictureInfoFlags {
        _bitfield_align_1: [],
        _bitfield_1: vk::StdVideoDecodeAV1PictureInfoFlags::new_bitfield_1(
            u32::from(picture.error_resilient_mode),
            u32::from(picture.disable_cdf_update),
            u32::from(picture.size.use_superres),
            u32::from(picture.size.render_and_frame_size_different),
            u32::from(picture.allow_screen_content_tools),
            u32::from(picture.is_filter_switchable),
            u32::from(picture.force_integer_mv),
            u32::from(picture.frame_size_override),
            u32::from(picture.buffer_removal_time_present),
            u32::from(picture.allow_intrabc),
            u32::from(picture.frame_refs_short_signaling),
            u32::from(picture.allow_high_precision_mv),
            u32::from(picture.is_motion_mode_switchable),
            u32::from(picture.use_ref_frame_mvs),
            u32::from(picture.disable_frame_end_update_cdf),
            u32::from(picture.allow_warped_motion),
            u32::from(picture.reduced_tx_set),
            u32::from(picture.reference_select),
            u32::from(picture.skip_mode_present),
            u32::from(picture.delta_parameters.delta_q_present),
            u32::from(picture.delta_parameters.delta_lf_present),
            u32::from(picture.delta_parameters.delta_lf_multi),
            u32::from(picture.segmentation.enabled),
            u32::from(picture.segmentation.update_map),
            u32::from(picture.segmentation.temporal_update),
            u32::from(picture.segmentation.update_data),
            u32::from(
                picture
                    .loop_restoration
                    .frame_restoration_type
                    .iter()
                    .any(|kind| *kind != 0),
            ),
            u32::from(
                picture.loop_restoration.frame_restoration_type[1] != 0
                    || picture.loop_restoration.frame_restoration_type[2] != 0,
            ),
            u32::from(picture.film_grain.apply_grain),
            0,
        ),
    }
}

fn std_film_grain(picture: &Picture) -> vk::StdVideoAV1FilmGrain {
    let grain = &picture.film_grain;
    vk::StdVideoAV1FilmGrain {
        flags: vk::StdVideoAV1FilmGrainFlags {
            _bitfield_align_1: [],
            _bitfield_1: vk::StdVideoAV1FilmGrainFlags::new_bitfield_1(
                u32::from(grain.chroma_scaling_from_luma),
                u32::from(grain.overlap_flag),
                u32::from(grain.clip_to_restricted_range),
                u32::from(grain.update_grain),
                0,
            ),
        },
        grain_scaling_minus_8: grain.grain_scaling_minus_8,
        ar_coeff_lag: grain.ar_coeff_lag,
        ar_coeff_shift_minus_6: grain.ar_coeff_shift_minus_6,
        grain_scale_shift: grain.grain_scale_shift,
        grain_seed: grain.grain_seed,
        film_grain_params_ref_idx: grain.film_grain_params_ref_idx,
        num_y_points: grain.num_y_points,
        point_y_value: grain.point_y_value,
        point_y_scaling: grain.point_y_scaling,
        num_cb_points: grain.num_cb_points,
        point_cb_value: grain.point_cb_value,
        point_cb_scaling: grain.point_cb_scaling,
        num_cr_points: grain.num_cr_points,
        point_cr_value: grain.point_cr_value,
        point_cr_scaling: grain.point_cr_scaling,
        ar_coeffs_y_plus_128: grain.ar_coeffs_y_plus_128,
        ar_coeffs_cb_plus_128: grain.ar_coeffs_cb_plus_128,
        ar_coeffs_cr_plus_128: grain.ar_coeffs_cr_plus_128,
        cb_mult: grain.cb_mult,
        cb_luma_mult: grain.cb_luma_mult,
        cb_offset: grain.cb_offset,
        cr_mult: grain.cr_mult,
        cr_luma_mult: grain.cr_luma_mult,
        cr_offset: grain.cr_offset,
    }
}
