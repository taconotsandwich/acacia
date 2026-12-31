use super::IntoFfi;
use crate::ffi_types::FfiAudioGranularOptions;
use acacia_audio_voice::voice::granular::AudioGranularOptions;

impl IntoFfi<FfiAudioGranularOptions> for AudioGranularOptions {
    fn into_ffi(self) -> FfiAudioGranularOptions {
        let options = self;
        FfiAudioGranularOptions {
            grains_per_second: options.grains_per_second,
            grain_seconds: options.grain_seconds,
            duration_spread: options.duration_spread,
            position_spread_seconds: options.position_spread_seconds,
            grain_pitch: options.grain_pitch,
            pitch_spread_semitones: options.pitch_spread_semitones,
            pan: options.pan,
            pan_spread: options.pan_spread,
            volume: options.volume,
            volume_spread: options.volume_spread,
            probability: options.probability,
            playback_rate: options.playback_rate,
            seed: options.seed,
            max_grains: options.max_grains,
            envelope: options.envelope as u8,
            looping: u8::from(options.looping),
        }
    }
}
