use crate::ffi_types::FfiAudioClipAnalysisOptions;
use acacia_scripting_core::StatusCode;

use crate::value;
use acacia_audio_analysis::{AudioClipAnalysisOptions, AudioEnvelopeMode, AudioEnvelopeOptions};

pub(super) fn decode(raw: &FfiAudioClipAnalysisOptions) -> Result<AudioClipAnalysisOptions, StatusCode> {
    if raw.flags & !63 != 0 {
        return Err(value::invalid("unknown clip analysis flags"));
    }
    #[cfg(not(feature = "analysis"))]
    if raw.flags & (4 | 8 | 16) != 0 {
        return Err(value::invalid(
            "spectral and onset analysis require the audio_analysis build feature",
        ));
    }
    let envelope = if raw.flags & 2 == 0 {
        None
    } else {
        Some(
            AudioEnvelopeOptions::default()
                .with_attack_ms(raw.envelope_attack_ms)
                .with_release_ms(raw.envelope_release_ms)
                .with_hop_size(raw.envelope_hop_size as usize)
                .with_mode(match raw.envelope_mode {
                    0 => AudioEnvelopeMode::Peak,
                    1 => AudioEnvelopeMode::Rms,
                    _ => return Err(value::invalid("invalid envelope mode")),
                }),
        )
    };
    let options = AudioClipAnalysisOptions::new(
        raw.start_frame,
        (raw.flags & 32 != 0).then_some(raw.end_frame),
        raw.flags & 1 != 0,
        envelope,
    );
    // The analysis crate can have its spectral fields while this crate's
    // feature is off; `new` fills them in that case.
    #[cfg(feature = "analysis")]
    let options = {
        let mut options = options;
        options.spectrum = if raw.flags & 4 == 0 {
            None
        } else {
            Some({
                let mut options = acacia_audio_analysis::AudioSpectrumOptions::default()
                    .with_window_size(raw.spectrum_window_size as usize)
                    .with_hop_size(raw.spectrum_hop_size as usize)
                    .with_window(window(raw.spectrum_window)?)
                    .with_min_hz(raw.spectrum_min_hz);
                options.max_hz = if raw.spectrum_max_hz == -1.0 {
                    None
                } else {
                    Some(raw.spectrum_max_hz)
                };
                options
            })
        };
        options.constant_q = if raw.flags & 8 == 0 {
            None
        } else {
            Some(
                acacia_audio_analysis::AudioConstantQOptions::default()
                    .with_min_hz(raw.constant_q_min_hz)
                    .with_bands(raw.constant_q_bands as usize)
                    .with_bands_per_octave(raw.constant_q_bands_per_octave as usize)
                    .with_hop_size(raw.constant_q_hop_size as usize)
                    .with_window(window(raw.constant_q_window)?),
            )
        };
        options.onset = if raw.flags & 16 == 0 {
            None
        } else {
            Some(
                acacia_audio_analysis::AudioOnsetOptions::default()
                    .with_window_size(raw.onset_window_size as usize)
                    .with_hop_size(raw.onset_hop_size as usize)
                    .with_sensitivity(raw.onset_sensitivity)
                    .with_history_ms(raw.onset_history_ms)
                    .with_min_interval_ms(raw.onset_min_interval_ms)
                    .with_silence_db(raw.onset_silence_db)
                    .with_event_capacity(raw.onset_event_capacity as usize),
            )
        };
        options
    };
    Ok(options)
}

#[cfg(feature = "analysis")]
fn window(value: u32) -> Result<acacia_audio_analysis::AudioSpectrumWindow, StatusCode> {
    let byte = u8::try_from(value).map_err(|_| value::invalid("invalid spectrum window"))?;
    super::super::analysis::window(byte)
}
