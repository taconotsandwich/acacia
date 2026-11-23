use acacia_scripting_core::{FfiAudioClipAnalysisOptions, StatusCode};

use acacia_audio_core::ffi::value;
use acacia_audio_mixer::{
    analysis::AudioClipAnalysisOptions, analysis::EnvelopeMode, analysis::EnvelopeOptions,
};

pub(super) fn decode(
    raw: &FfiAudioClipAnalysisOptions,
) -> Result<AudioClipAnalysisOptions, StatusCode> {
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
        Some(EnvelopeOptions {
            attack_ms: raw.envelope_attack_ms,
            release_ms: raw.envelope_release_ms,
            hop_size: raw.envelope_hop_size as usize,
            mode: match raw.envelope_mode {
                0 => EnvelopeMode::Peak,
                1 => EnvelopeMode::Rms,
                _ => return Err(value::invalid("invalid envelope mode")),
            },
        })
    };
    Ok(AudioClipAnalysisOptions {
        start_frame: raw.start_frame,
        end_frame: (raw.flags & 32 != 0).then_some(raw.end_frame),
        loudness: raw.flags & 1 != 0,
        envelope,
        #[cfg(feature = "analysis")]
        spectrum: if raw.flags & 4 == 0 {
            None
        } else {
            Some(acacia_audio_mixer::analysis::SpectrumOptions {
                window_size: raw.spectrum_window_size as usize,
                hop_size: raw.spectrum_hop_size as usize,
                window: window(raw.spectrum_window)?,
                min_hz: raw.spectrum_min_hz,
                max_hz: if raw.spectrum_max_hz == -1.0 {
                    None
                } else {
                    Some(raw.spectrum_max_hz)
                },
            })
        },
        #[cfg(feature = "analysis")]
        constant_q: if raw.flags & 8 == 0 {
            None
        } else {
            Some(acacia_audio_mixer::analysis::ConstantQOptions {
                min_hz: raw.constant_q_min_hz,
                bands: raw.constant_q_bands as usize,
                bands_per_octave: raw.constant_q_bands_per_octave as usize,
                hop_size: raw.constant_q_hop_size as usize,
                window: window(raw.constant_q_window)?,
            })
        },
        #[cfg(feature = "analysis")]
        onset: if raw.flags & 16 == 0 {
            None
        } else {
            Some(acacia_audio_mixer::analysis::OnsetOptions {
                window_size: raw.onset_window_size as usize,
                hop_size: raw.onset_hop_size as usize,
                sensitivity: raw.onset_sensitivity,
                history_ms: raw.onset_history_ms,
                min_interval_ms: raw.onset_min_interval_ms,
                silence_db: raw.onset_silence_db,
                event_capacity: raw.onset_event_capacity as usize,
            })
        },
    })
}

#[cfg(feature = "analysis")]
fn window(value: u32) -> Result<acacia_audio_mixer::analysis::SpectrumWindow, StatusCode> {
    let byte = u8::try_from(value).map_err(|_| value::invalid("invalid spectrum window"))?;
    super::super::analysis::window(byte)
}
