use super::*;

pub(super) fn multiband_low_crossover_default() -> f32 {
    MultibandDynamics::PARAMS[MultibandDynamics::LOW_CROSSOVER_HZ].default
}
pub(super) fn multiband_high_crossover_default() -> f32 {
    MultibandDynamics::PARAMS[MultibandDynamics::HIGH_CROSSOVER_HZ].default
}

pub(super) fn pitch_semitones_default() -> f32 {
    PitchShift::PARAMS[PitchShift::SEMITONES].default
}
pub(super) fn pitch_mix_default() -> f32 {
    PitchShift::PARAMS[PitchShift::MIX].default
}

pub(super) fn low_pass_cutoff_default() -> f32 {
    LowPass::PARAMS[LowPass::CUTOFF].default
}

pub(super) fn high_pass_cutoff_default() -> f32 {
    HighPass::PARAMS[HighPass::CUTOFF].default
}

pub(super) fn band_pass_cutoff_default() -> f32 {
    BandPass::PARAMS[BandPass::CUTOFF].default
}

pub(super) fn notch_cutoff_default() -> f32 {
    Notch::PARAMS[Notch::CUTOFF].default
}

pub(super) fn low_shelf_cutoff_default() -> f32 {
    LowShelf::PARAMS[LowShelf::CUTOFF].default
}

pub(super) fn high_shelf_cutoff_default() -> f32 {
    HighShelf::PARAMS[HighShelf::CUTOFF].default
}

pub(super) fn peaking_cutoff_default() -> f32 {
    Peaking::PARAMS[Peaking::CUTOFF].default
}

pub(super) fn low_pass_q_default() -> f32 {
    LowPass::PARAMS[LowPass::Q].default
}

pub(super) fn high_pass_q_default() -> f32 {
    HighPass::PARAMS[HighPass::Q].default
}

pub(super) fn band_pass_q_default() -> f32 {
    BandPass::PARAMS[BandPass::Q].default
}

pub(super) fn notch_q_default() -> f32 {
    Notch::PARAMS[Notch::Q].default
}

pub(super) fn peaking_q_default() -> f32 {
    Peaking::PARAMS[Peaking::Q].default
}

pub(super) fn gain_db_default() -> f32 {
    Gain::PARAMS[Gain::GAIN_DB].default
}

pub(super) fn low_shelf_gain_default() -> f32 {
    LowShelf::PARAMS[LowShelf::GAIN_DB].default
}

pub(super) fn high_shelf_gain_default() -> f32 {
    HighShelf::PARAMS[HighShelf::GAIN_DB].default
}

pub(super) fn peaking_gain_default() -> f32 {
    Peaking::PARAMS[Peaking::GAIN_DB].default
}

pub(super) fn pan_default() -> f32 {
    Pan::PARAMS[Pan::PAN].default
}

pub(super) fn delay_time_default() -> f32 {
    Delay::PARAMS[Delay::TIME_MS].default
}

pub(super) fn delay_feedback_default() -> f32 {
    Delay::PARAMS[Delay::FEEDBACK].default
}

pub(super) fn delay_mix_default() -> f32 {
    Delay::PARAMS[Delay::MIX].default
}

pub(super) fn compressor_threshold_default() -> f32 {
    Compressor::PARAMS[Compressor::THRESHOLD_DB].default
}

pub(super) fn compressor_ratio_default() -> f32 {
    Compressor::PARAMS[Compressor::RATIO].default
}

pub(super) fn compressor_attack_default() -> f32 {
    Compressor::PARAMS[Compressor::ATTACK_MS].default
}

pub(super) fn compressor_release_default() -> f32 {
    Compressor::PARAMS[Compressor::RELEASE_MS].default
}

pub(super) fn compressor_makeup_default() -> f32 {
    Compressor::PARAMS[Compressor::MAKEUP_DB].default
}

pub(super) fn limiter_ceiling_default() -> f32 {
    Limiter::PARAMS[Limiter::CEILING_DB].default
}

pub(super) fn limiter_lookahead_default() -> f32 {
    Limiter::PARAMS[Limiter::LOOKAHEAD_MS].default
}

pub(super) fn limiter_release_default() -> f32 {
    Limiter::PARAMS[Limiter::RELEASE_MS].default
}

pub(super) fn gate_threshold_default() -> f32 {
    Gate::PARAMS[Gate::THRESHOLD_DB].default
}

pub(super) fn gate_attack_default() -> f32 {
    Gate::PARAMS[Gate::ATTACK_MS].default
}

pub(super) fn gate_release_default() -> f32 {
    Gate::PARAMS[Gate::RELEASE_MS].default
}

pub(super) fn gate_hold_default() -> f32 {
    Gate::PARAMS[Gate::HOLD_MS].default
}

pub(super) fn reverb_room_size_default() -> f32 {
    Reverb::PARAMS[Reverb::ROOM_SIZE].default
}

pub(super) fn reverb_damping_default() -> f32 {
    Reverb::PARAMS[Reverb::DAMPING].default
}

pub(super) fn reverb_pre_delay_default() -> f32 {
    Reverb::PARAMS[Reverb::PRE_DELAY_MS].default
}

pub(super) fn reverb_mix_default() -> f32 {
    Reverb::PARAMS[Reverb::MIX].default
}

pub(super) fn reverb_decay_default() -> f32 {
    Reverb::PARAMS[Reverb::DECAY_SECONDS].default
}

#[cfg(feature = "convolution")]
pub(super) fn convolution_mix_default() -> f32 {
    ConvolutionReverb::PARAMS[ConvolutionReverb::MIX].default
}

#[cfg(feature = "convolution")]
pub(super) fn convolution_gain_default() -> f32 {
    ConvolutionReverb::PARAMS[ConvolutionReverb::GAIN_DB].default
}

pub(super) fn chorus_rate_hz_default() -> f32 {
    Chorus::PARAMS[0].default
}
pub(super) fn chorus_depth_ms_default() -> f32 {
    Chorus::PARAMS[1].default
}
pub(super) fn chorus_delay_ms_default() -> f32 {
    Chorus::PARAMS[2].default
}
pub(super) fn chorus_feedback_default() -> f32 {
    Chorus::PARAMS[3].default
}
pub(super) fn chorus_mix_default() -> f32 {
    Chorus::PARAMS[4].default
}
pub(super) fn flanger_rate_hz_default() -> f32 {
    Flanger::PARAMS[0].default
}
pub(super) fn flanger_depth_ms_default() -> f32 {
    Flanger::PARAMS[1].default
}
pub(super) fn flanger_delay_ms_default() -> f32 {
    Flanger::PARAMS[2].default
}
pub(super) fn flanger_feedback_default() -> f32 {
    Flanger::PARAMS[3].default
}
pub(super) fn flanger_mix_default() -> f32 {
    Flanger::PARAMS[4].default
}
pub(super) fn phaser_rate_hz_default() -> f32 {
    Phaser::PARAMS[0].default
}
pub(super) fn phaser_low_hz_default() -> f32 {
    Phaser::PARAMS[1].default
}
pub(super) fn phaser_high_hz_default() -> f32 {
    Phaser::PARAMS[2].default
}
pub(super) fn phaser_feedback_default() -> f32 {
    Phaser::PARAMS[3].default
}
pub(super) fn phaser_mix_default() -> f32 {
    Phaser::PARAMS[4].default
}
pub(super) fn tremolo_rate_hz_default() -> f32 {
    Tremolo::PARAMS[0].default
}
pub(super) fn tremolo_depth_default() -> f32 {
    Tremolo::PARAMS[1].default
}
pub(super) fn distortion_drive_db_default() -> f32 {
    Distortion::PARAMS[0].default
}
pub(super) fn distortion_mix_default() -> f32 {
    Distortion::PARAMS[1].default
}
pub(super) fn distortion_output_db_default() -> f32 {
    Distortion::PARAMS[2].default
}
pub(super) fn bitcrusher_bits_default() -> f32 {
    Bitcrusher::PARAMS[0].default
}
pub(super) fn bitcrusher_downsample_default() -> f32 {
    Bitcrusher::PARAMS[1].default
}
pub(super) fn bitcrusher_mix_default() -> f32 {
    Bitcrusher::PARAMS[2].default
}
pub(super) fn eq_low_frequency_default() -> f32 {
    Eq::PARAMS[0].default
}
pub(super) fn eq_low_q_default() -> f32 {
    Eq::PARAMS[1].default
}
pub(super) fn eq_low_gain_db_default() -> f32 {
    Eq::PARAMS[2].default
}
pub(super) fn eq_low_mid_frequency_default() -> f32 {
    Eq::PARAMS[3].default
}
pub(super) fn eq_low_mid_q_default() -> f32 {
    Eq::PARAMS[4].default
}
pub(super) fn eq_low_mid_gain_db_default() -> f32 {
    Eq::PARAMS[5].default
}
pub(super) fn eq_high_mid_frequency_default() -> f32 {
    Eq::PARAMS[6].default
}
pub(super) fn eq_high_mid_q_default() -> f32 {
    Eq::PARAMS[7].default
}
pub(super) fn eq_high_mid_gain_db_default() -> f32 {
    Eq::PARAMS[8].default
}
pub(super) fn eq_high_frequency_default() -> f32 {
    Eq::PARAMS[9].default
}
pub(super) fn eq_high_q_default() -> f32 {
    Eq::PARAMS[10].default
}
pub(super) fn eq_high_gain_db_default() -> f32 {
    Eq::PARAMS[11].default
}
pub(super) fn normalize_fade_ms_default() -> f32 {
    Normalize::PARAMS[Normalize::FADE_MS].default
}
pub(super) fn normalize_threshold_default() -> f32 {
    Normalize::PARAMS[Normalize::THRESHOLD].default
}
pub(super) fn normalize_max_gain_default() -> f32 {
    Normalize::PARAMS[Normalize::MAX_GAIN].default
}
