use super::*;

pub(super) fn multiband_low_crossover_default() -> f32 {
    float(&MultibandDynamics::PARAMS[MultibandDynamics::LOW_CROSSOVER_HZ])
}
pub(super) fn multiband_high_crossover_default() -> f32 {
    float(&MultibandDynamics::PARAMS[MultibandDynamics::HIGH_CROSSOVER_HZ])
}
pub(super) fn multiband_top_crossover_default() -> f32 {
    float(&MultibandDynamics::PARAMS[MultibandDynamics::TOP_CROSSOVER_HZ])
}
pub(super) fn multiband_top_crossover_is_default(value: &f32) -> bool {
    *value == multiband_top_crossover_default()
}

pub(super) fn pitch_semitones_default() -> f32 {
    float(&PitchShift::PARAMS[PitchShift::SEMITONES])
}
pub(super) fn pitch_mix_default() -> f32 {
    float(&PitchShift::PARAMS[PitchShift::MIX])
}

pub(super) fn harmonizer_voice_1_semitones_default() -> f32 {
    float(&Harmonizer::PARAMS[Harmonizer::VOICE_1_SEMITONES])
}
pub(super) fn harmonizer_voice_1_level_default() -> f32 {
    float(&Harmonizer::PARAMS[Harmonizer::VOICE_1_LEVEL])
}
pub(super) fn harmonizer_voice_2_semitones_default() -> f32 {
    float(&Harmonizer::PARAMS[Harmonizer::VOICE_2_SEMITONES])
}
pub(super) fn harmonizer_voice_2_level_default() -> f32 {
    float(&Harmonizer::PARAMS[Harmonizer::VOICE_2_LEVEL])
}
pub(super) fn harmonizer_mix_default() -> f32 {
    float(&Harmonizer::PARAMS[Harmonizer::MIX])
}

pub(super) fn low_pass_cutoff_default() -> f32 {
    float(&LowPass::PARAMS[LowPass::CUTOFF])
}

pub(super) fn high_pass_cutoff_default() -> f32 {
    float(&HighPass::PARAMS[HighPass::CUTOFF])
}

pub(super) fn band_pass_cutoff_default() -> f32 {
    float(&BandPass::PARAMS[BandPass::CUTOFF])
}

pub(super) fn notch_cutoff_default() -> f32 {
    float(&Notch::PARAMS[Notch::CUTOFF])
}

pub(super) fn low_shelf_cutoff_default() -> f32 {
    float(&LowShelf::PARAMS[LowShelf::CUTOFF])
}

pub(super) fn high_shelf_cutoff_default() -> f32 {
    float(&HighShelf::PARAMS[HighShelf::CUTOFF])
}

pub(super) fn peaking_cutoff_default() -> f32 {
    float(&Peaking::PARAMS[Peaking::CUTOFF])
}

pub(super) fn low_pass_q_default() -> f32 {
    float(&LowPass::PARAMS[LowPass::Q])
}

pub(super) fn high_pass_q_default() -> f32 {
    float(&HighPass::PARAMS[HighPass::Q])
}

pub(super) fn band_pass_q_default() -> f32 {
    float(&BandPass::PARAMS[BandPass::Q])
}

pub(super) fn notch_q_default() -> f32 {
    float(&Notch::PARAMS[Notch::Q])
}

pub(super) fn peaking_q_default() -> f32 {
    float(&Peaking::PARAMS[Peaking::Q])
}

pub(super) fn gain_db_default() -> f32 {
    float(&Gain::PARAMS[Gain::GAIN_DB])
}

pub(super) fn low_shelf_gain_default() -> f32 {
    float(&LowShelf::PARAMS[LowShelf::GAIN_DB])
}

pub(super) fn high_shelf_gain_default() -> f32 {
    float(&HighShelf::PARAMS[HighShelf::GAIN_DB])
}

pub(super) fn peaking_gain_default() -> f32 {
    float(&Peaking::PARAMS[Peaking::GAIN_DB])
}

pub(super) fn pan_default() -> f32 {
    float(&Pan::PARAMS[Pan::PAN])
}

pub(super) fn delay_time_default() -> f32 {
    float(&Delay::PARAMS[Delay::TIME_MS])
}

pub(super) fn delay_feedback_default() -> f32 {
    float(&Delay::PARAMS[Delay::FEEDBACK])
}

pub(super) fn delay_mix_default() -> f32 {
    float(&Delay::PARAMS[Delay::MIX])
}

pub(super) fn compressor_threshold_default() -> f32 {
    float(&Compressor::PARAMS[Compressor::THRESHOLD_DB])
}

pub(super) fn compressor_ratio_default() -> f32 {
    float(&Compressor::PARAMS[Compressor::RATIO])
}

pub(super) fn compressor_attack_default() -> f32 {
    float(&Compressor::PARAMS[Compressor::ATTACK_MS])
}

pub(super) fn compressor_release_default() -> f32 {
    float(&Compressor::PARAMS[Compressor::RELEASE_MS])
}

pub(super) fn compressor_makeup_default() -> f32 {
    float(&Compressor::PARAMS[Compressor::MAKEUP_DB])
}

pub(super) fn limiter_ceiling_default() -> f32 {
    float(&Limiter::PARAMS[Limiter::CEILING_DB])
}

pub(super) fn limiter_lookahead_default() -> f32 {
    float(&Limiter::PARAMS[Limiter::LOOKAHEAD_MS])
}

pub(super) fn limiter_release_default() -> f32 {
    float(&Limiter::PARAMS[Limiter::RELEASE_MS])
}

pub(super) fn gate_threshold_default() -> f32 {
    float(&Gate::PARAMS[Gate::THRESHOLD_DB])
}

pub(super) fn gate_attack_default() -> f32 {
    float(&Gate::PARAMS[Gate::ATTACK_MS])
}

pub(super) fn gate_release_default() -> f32 {
    float(&Gate::PARAMS[Gate::RELEASE_MS])
}

pub(super) fn gate_hold_default() -> f32 {
    float(&Gate::PARAMS[Gate::HOLD_MS])
}

pub(super) fn reverb_room_size_default() -> f32 {
    float(&Reverb::PARAMS[Reverb::ROOM_SIZE])
}

pub(super) fn reverb_damping_default() -> f32 {
    float(&Reverb::PARAMS[Reverb::DAMPING])
}

pub(super) fn reverb_pre_delay_default() -> f32 {
    float(&Reverb::PARAMS[Reverb::PRE_DELAY_MS])
}

pub(super) fn reverb_mix_default() -> f32 {
    float(&Reverb::PARAMS[Reverb::MIX])
}

pub(super) fn reverb_decay_default() -> f32 {
    float(&Reverb::PARAMS[Reverb::DECAY_SECONDS])
}

#[cfg(feature = "convolution")]
pub(super) fn convolution_mix_default() -> f32 {
    float(&ConvolutionReverb::PARAMS[ConvolutionReverb::MIX])
}

#[cfg(feature = "convolution")]
pub(super) fn convolution_gain_default() -> f32 {
    float(&ConvolutionReverb::PARAMS[ConvolutionReverb::GAIN_DB])
}

pub(super) fn chorus_rate_hz_default() -> f32 {
    float(&Chorus::PARAMS[0])
}
pub(super) fn chorus_depth_ms_default() -> f32 {
    float(&Chorus::PARAMS[1])
}
pub(super) fn chorus_delay_ms_default() -> f32 {
    float(&Chorus::PARAMS[2])
}
pub(super) fn chorus_feedback_default() -> f32 {
    float(&Chorus::PARAMS[3])
}
pub(super) fn chorus_mix_default() -> f32 {
    float(&Chorus::PARAMS[4])
}
pub(super) fn flanger_rate_hz_default() -> f32 {
    float(&Flanger::PARAMS[0])
}
pub(super) fn flanger_depth_ms_default() -> f32 {
    float(&Flanger::PARAMS[1])
}
pub(super) fn flanger_delay_ms_default() -> f32 {
    float(&Flanger::PARAMS[2])
}
pub(super) fn flanger_feedback_default() -> f32 {
    float(&Flanger::PARAMS[3])
}
pub(super) fn flanger_mix_default() -> f32 {
    float(&Flanger::PARAMS[4])
}
pub(super) fn phaser_rate_hz_default() -> f32 {
    float(&Phaser::PARAMS[0])
}
pub(super) fn phaser_low_hz_default() -> f32 {
    float(&Phaser::PARAMS[1])
}
pub(super) fn phaser_high_hz_default() -> f32 {
    float(&Phaser::PARAMS[2])
}
pub(super) fn phaser_feedback_default() -> f32 {
    float(&Phaser::PARAMS[3])
}
pub(super) fn phaser_mix_default() -> f32 {
    float(&Phaser::PARAMS[4])
}
pub(super) fn tremolo_rate_hz_default() -> f32 {
    float(&Tremolo::PARAMS[0])
}
pub(super) fn tremolo_depth_default() -> f32 {
    float(&Tremolo::PARAMS[1])
}
pub(super) fn distortion_drive_db_default() -> f32 {
    float(&Distortion::PARAMS[0])
}
pub(super) fn distortion_mix_default() -> f32 {
    float(&Distortion::PARAMS[1])
}
pub(super) fn distortion_output_db_default() -> f32 {
    float(&Distortion::PARAMS[2])
}
pub(super) fn bitcrusher_bits_default() -> f32 {
    float(&Bitcrusher::PARAMS[0])
}
pub(super) fn bitcrusher_downsample_default() -> f32 {
    float(&Bitcrusher::PARAMS[1])
}
pub(super) fn bitcrusher_mix_default() -> f32 {
    float(&Bitcrusher::PARAMS[2])
}
pub(super) fn eq_low_frequency_default() -> f32 {
    float(&Eq::PARAMS[0])
}
pub(super) fn eq_low_q_default() -> f32 {
    float(&Eq::PARAMS[1])
}
pub(super) fn eq_low_gain_db_default() -> f32 {
    float(&Eq::PARAMS[2])
}
pub(super) fn eq_low_mid_frequency_default() -> f32 {
    float(&Eq::PARAMS[3])
}
pub(super) fn eq_low_mid_q_default() -> f32 {
    float(&Eq::PARAMS[4])
}
pub(super) fn eq_low_mid_gain_db_default() -> f32 {
    float(&Eq::PARAMS[5])
}
pub(super) fn eq_high_mid_frequency_default() -> f32 {
    float(&Eq::PARAMS[6])
}
pub(super) fn eq_high_mid_q_default() -> f32 {
    float(&Eq::PARAMS[7])
}
pub(super) fn eq_high_mid_gain_db_default() -> f32 {
    float(&Eq::PARAMS[8])
}
pub(super) fn eq_high_frequency_default() -> f32 {
    float(&Eq::PARAMS[9])
}
pub(super) fn eq_high_q_default() -> f32 {
    float(&Eq::PARAMS[10])
}
pub(super) fn eq_sub_frequency_default() -> f32 {
    float(&Eq::PARAMS[Eq::SUB_FREQUENCY])
}
pub(super) fn eq_sub_q_default() -> f32 {
    float(&Eq::PARAMS[Eq::SUB_Q])
}
pub(super) fn eq_sub_gain_db_default() -> f32 {
    float(&Eq::PARAMS[Eq::SUB_GAIN_DB])
}
pub(super) fn eq_air_frequency_default() -> f32 {
    float(&Eq::PARAMS[Eq::AIR_FREQUENCY])
}
pub(super) fn eq_air_q_default() -> f32 {
    float(&Eq::PARAMS[Eq::AIR_Q])
}
pub(super) fn eq_air_gain_db_default() -> f32 {
    float(&Eq::PARAMS[Eq::AIR_GAIN_DB])
}
/// Keeps the added bands out of a document that does not change them, so old
/// configurations serialize to the same text.
pub(super) fn eq_is_default<const INDEX: usize>(value: &f32) -> bool {
    *value == float(&Eq::PARAMS[INDEX])
}
pub(super) fn eq_high_gain_db_default() -> f32 {
    float(&Eq::PARAMS[11])
}
pub(super) fn normalize_fade_ms_default() -> f32 {
    float(&Normalize::PARAMS[Normalize::FADE_MS])
}
pub(super) fn normalize_threshold_default() -> f32 {
    float(&Normalize::PARAMS[Normalize::THRESHOLD])
}
pub(super) fn normalize_max_gain_default() -> f32 {
    float(&Normalize::PARAMS[Normalize::MAX_GAIN])
}

fn float(parameter: &crate::effects::AudioEffectParameterInfo) -> f32 {
    crate::engine::float_bounds(parameter)
        .expect("built-in float parameter")
        .2
}
