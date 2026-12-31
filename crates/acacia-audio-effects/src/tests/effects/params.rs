//! Every parameter enum names the effect's parameter table in order.

use super::*;
use crate::effects::AudioEffectKind;

fn pascal(name: &str) -> String {
    name.split('_')
        .map(|part| {
            let mut chars = part.chars();
            chars
                .next()
                .map(|first| first.to_uppercase().chain(chars).collect::<String>())
                .unwrap_or_default()
        })
        .collect()
}

const TABLES: &[(AudioEffectKind, &[(usize, &str)])] = &[
    (
        AudioEffectKind::LowPass,
        &[
            (AudioLowPassParam::Cutoff as usize, "Cutoff"),
            (AudioLowPassParam::Q as usize, "Q"),
        ],
    ),
    (
        AudioEffectKind::HighPass,
        &[
            (AudioHighPassParam::Cutoff as usize, "Cutoff"),
            (AudioHighPassParam::Q as usize, "Q"),
        ],
    ),
    (
        AudioEffectKind::BandPass,
        &[
            (AudioBandPassParam::Cutoff as usize, "Cutoff"),
            (AudioBandPassParam::Q as usize, "Q"),
        ],
    ),
    (
        AudioEffectKind::Notch,
        &[
            (AudioNotchParam::Cutoff as usize, "Cutoff"),
            (AudioNotchParam::Q as usize, "Q"),
        ],
    ),
    (
        AudioEffectKind::LowShelf,
        &[
            (AudioLowShelfParam::Cutoff as usize, "Cutoff"),
            (AudioLowShelfParam::GainDb as usize, "GainDb"),
        ],
    ),
    (
        AudioEffectKind::HighShelf,
        &[
            (AudioHighShelfParam::Cutoff as usize, "Cutoff"),
            (AudioHighShelfParam::GainDb as usize, "GainDb"),
        ],
    ),
    (
        AudioEffectKind::Peaking,
        &[
            (AudioPeakingParam::Cutoff as usize, "Cutoff"),
            (AudioPeakingParam::Q as usize, "Q"),
            (AudioPeakingParam::GainDb as usize, "GainDb"),
        ],
    ),
    (AudioEffectKind::Gain, &[(AudioGainParam::GainDb as usize, "GainDb")]),
    (AudioEffectKind::Pan, &[(AudioPanParam::Pan as usize, "Pan")]),
    (
        AudioEffectKind::Delay,
        &[
            (AudioDelayParam::TimeMs as usize, "TimeMs"),
            (AudioDelayParam::Feedback as usize, "Feedback"),
            (AudioDelayParam::Mix as usize, "Mix"),
        ],
    ),
    (
        AudioEffectKind::Compressor,
        &[
            (AudioCompressorParam::ThresholdDb as usize, "ThresholdDb"),
            (AudioCompressorParam::Ratio as usize, "Ratio"),
            (AudioCompressorParam::AttackMs as usize, "AttackMs"),
            (AudioCompressorParam::ReleaseMs as usize, "ReleaseMs"),
            (AudioCompressorParam::MakeupDb as usize, "MakeupDb"),
        ],
    ),
    (
        AudioEffectKind::Limiter,
        &[
            (AudioLimiterParam::CeilingDb as usize, "CeilingDb"),
            (AudioLimiterParam::LookaheadMs as usize, "LookaheadMs"),
            (AudioLimiterParam::ReleaseMs as usize, "ReleaseMs"),
        ],
    ),
    (
        AudioEffectKind::Gate,
        &[
            (AudioGateParam::ThresholdDb as usize, "ThresholdDb"),
            (AudioGateParam::AttackMs as usize, "AttackMs"),
            (AudioGateParam::ReleaseMs as usize, "ReleaseMs"),
            (AudioGateParam::HoldMs as usize, "HoldMs"),
        ],
    ),
    (
        AudioEffectKind::Reverb,
        &[
            (AudioReverbParam::RoomSize as usize, "RoomSize"),
            (AudioReverbParam::Damping as usize, "Damping"),
            (AudioReverbParam::PreDelayMs as usize, "PreDelayMs"),
            (AudioReverbParam::Mix as usize, "Mix"),
            (AudioReverbParam::DecaySeconds as usize, "DecaySeconds"),
        ],
    ),
    (
        AudioEffectKind::ConvolutionReverb,
        &[
            (AudioConvolutionReverbParam::Mix as usize, "Mix"),
            (AudioConvolutionReverbParam::GainDb as usize, "GainDb"),
        ],
    ),
    (
        AudioEffectKind::Eq,
        &[
            (AudioEqParam::LowFrequency as usize, "LowFrequency"),
            (AudioEqParam::LowQ as usize, "LowQ"),
            (AudioEqParam::LowGainDb as usize, "LowGainDb"),
            (AudioEqParam::LowMidFrequency as usize, "LowMidFrequency"),
            (AudioEqParam::LowMidQ as usize, "LowMidQ"),
            (AudioEqParam::LowMidGainDb as usize, "LowMidGainDb"),
            (AudioEqParam::HighMidFrequency as usize, "HighMidFrequency"),
            (AudioEqParam::HighMidQ as usize, "HighMidQ"),
            (AudioEqParam::HighMidGainDb as usize, "HighMidGainDb"),
            (AudioEqParam::HighFrequency as usize, "HighFrequency"),
            (AudioEqParam::HighQ as usize, "HighQ"),
            (AudioEqParam::HighGainDb as usize, "HighGainDb"),
            (AudioEqParam::SubFrequency as usize, "SubFrequency"),
            (AudioEqParam::SubQ as usize, "SubQ"),
            (AudioEqParam::SubGainDb as usize, "SubGainDb"),
            (AudioEqParam::AirFrequency as usize, "AirFrequency"),
            (AudioEqParam::AirQ as usize, "AirQ"),
            (AudioEqParam::AirGainDb as usize, "AirGainDb"),
        ],
    ),
    (
        AudioEffectKind::Chorus,
        &[
            (AudioChorusParam::RateHz as usize, "RateHz"),
            (AudioChorusParam::DepthMs as usize, "DepthMs"),
            (AudioChorusParam::DelayMs as usize, "DelayMs"),
            (AudioChorusParam::Feedback as usize, "Feedback"),
            (AudioChorusParam::Mix as usize, "Mix"),
        ],
    ),
    (
        AudioEffectKind::Flanger,
        &[
            (AudioFlangerParam::RateHz as usize, "RateHz"),
            (AudioFlangerParam::DepthMs as usize, "DepthMs"),
            (AudioFlangerParam::DelayMs as usize, "DelayMs"),
            (AudioFlangerParam::Feedback as usize, "Feedback"),
            (AudioFlangerParam::Mix as usize, "Mix"),
        ],
    ),
    (
        AudioEffectKind::Phaser,
        &[
            (AudioPhaserParam::RateHz as usize, "RateHz"),
            (AudioPhaserParam::LowHz as usize, "LowHz"),
            (AudioPhaserParam::HighHz as usize, "HighHz"),
            (AudioPhaserParam::Feedback as usize, "Feedback"),
            (AudioPhaserParam::Mix as usize, "Mix"),
        ],
    ),
    (
        AudioEffectKind::Tremolo,
        &[
            (AudioTremoloParam::RateHz as usize, "RateHz"),
            (AudioTremoloParam::Depth as usize, "Depth"),
        ],
    ),
    (
        AudioEffectKind::Distortion,
        &[
            (AudioDistortionParam::DriveDb as usize, "DriveDb"),
            (AudioDistortionParam::Mix as usize, "Mix"),
            (AudioDistortionParam::OutputDb as usize, "OutputDb"),
        ],
    ),
    (
        AudioEffectKind::Bitcrusher,
        &[
            (AudioBitcrusherParam::Bits as usize, "Bits"),
            (AudioBitcrusherParam::Downsample as usize, "Downsample"),
            (AudioBitcrusherParam::Mix as usize, "Mix"),
        ],
    ),
    (
        AudioEffectKind::PitchShift,
        &[
            (AudioPitchShiftParam::Semitones as usize, "Semitones"),
            (AudioPitchShiftParam::Mix as usize, "Mix"),
        ],
    ),
    (
        AudioEffectKind::Normalize,
        &[
            (AudioNormalizeParam::FadeMs as usize, "FadeMs"),
            (AudioNormalizeParam::Threshold as usize, "Threshold"),
            (AudioNormalizeParam::MaxGain as usize, "MaxGain"),
        ],
    ),
    (
        AudioEffectKind::MultibandDynamics,
        &[
            (AudioMultibandDynamicsParam::LowCrossoverHz as usize, "LowCrossoverHz"),
            (AudioMultibandDynamicsParam::HighCrossoverHz as usize, "HighCrossoverHz"),
            (
                AudioMultibandDynamicsParam::LowUpperThresholdDb as usize,
                "LowUpperThresholdDb",
            ),
            (AudioMultibandDynamicsParam::LowUpperRatio as usize, "LowUpperRatio"),
            (
                AudioMultibandDynamicsParam::LowLowerThresholdDb as usize,
                "LowLowerThresholdDb",
            ),
            (AudioMultibandDynamicsParam::LowLowerRatio as usize, "LowLowerRatio"),
            (AudioMultibandDynamicsParam::LowAttackMs as usize, "LowAttackMs"),
            (AudioMultibandDynamicsParam::LowReleaseMs as usize, "LowReleaseMs"),
            (AudioMultibandDynamicsParam::LowGainDb as usize, "LowGainDb"),
            (
                AudioMultibandDynamicsParam::MidUpperThresholdDb as usize,
                "MidUpperThresholdDb",
            ),
            (AudioMultibandDynamicsParam::MidUpperRatio as usize, "MidUpperRatio"),
            (
                AudioMultibandDynamicsParam::MidLowerThresholdDb as usize,
                "MidLowerThresholdDb",
            ),
            (AudioMultibandDynamicsParam::MidLowerRatio as usize, "MidLowerRatio"),
            (AudioMultibandDynamicsParam::MidAttackMs as usize, "MidAttackMs"),
            (AudioMultibandDynamicsParam::MidReleaseMs as usize, "MidReleaseMs"),
            (AudioMultibandDynamicsParam::MidGainDb as usize, "MidGainDb"),
            (
                AudioMultibandDynamicsParam::HighUpperThresholdDb as usize,
                "HighUpperThresholdDb",
            ),
            (AudioMultibandDynamicsParam::HighUpperRatio as usize, "HighUpperRatio"),
            (
                AudioMultibandDynamicsParam::HighLowerThresholdDb as usize,
                "HighLowerThresholdDb",
            ),
            (AudioMultibandDynamicsParam::HighLowerRatio as usize, "HighLowerRatio"),
            (AudioMultibandDynamicsParam::HighAttackMs as usize, "HighAttackMs"),
            (AudioMultibandDynamicsParam::HighReleaseMs as usize, "HighReleaseMs"),
            (AudioMultibandDynamicsParam::HighGainDb as usize, "HighGainDb"),
            (AudioMultibandDynamicsParam::LookaheadMs as usize, "LookaheadMs"),
            (AudioMultibandDynamicsParam::TopCrossoverHz as usize, "TopCrossoverHz"),
            (
                AudioMultibandDynamicsParam::TopUpperThresholdDb as usize,
                "TopUpperThresholdDb",
            ),
            (AudioMultibandDynamicsParam::TopUpperRatio as usize, "TopUpperRatio"),
            (
                AudioMultibandDynamicsParam::TopLowerThresholdDb as usize,
                "TopLowerThresholdDb",
            ),
            (AudioMultibandDynamicsParam::TopLowerRatio as usize, "TopLowerRatio"),
            (AudioMultibandDynamicsParam::TopAttackMs as usize, "TopAttackMs"),
            (AudioMultibandDynamicsParam::TopReleaseMs as usize, "TopReleaseMs"),
            (AudioMultibandDynamicsParam::TopGainDb as usize, "TopGainDb"),
            (AudioMultibandDynamicsParam::TopMix as usize, "TopMix"),
        ],
    ),
    (
        AudioEffectKind::Harmonizer,
        &[
            (AudioHarmonizerParam::Voice1Semitones as usize, "Voice1Semitones"),
            (AudioHarmonizerParam::Voice1Level as usize, "Voice1Level"),
            (AudioHarmonizerParam::Voice2Semitones as usize, "Voice2Semitones"),
            (AudioHarmonizerParam::Voice2Level as usize, "Voice2Level"),
            (AudioHarmonizerParam::Mix as usize, "Mix"),
        ],
    ),
];

#[test]
fn each_parameter_enum_lists_its_kind_parameters_in_order() {
    let mut covered = 0;
    for (kind, entries) in TABLES {
        let params = crate::engine::effect_params(*kind);
        covered += 1;
        if cfg!(not(feature = "convolution")) && *kind == AudioEffectKind::ConvolutionReverb {
            assert!(
                params.is_empty(),
                "a build without convolution has no convolution parameters"
            );
            continue;
        }
        assert_eq!(params.len(), entries.len(), "{kind:?}");
        for (index, name) in *entries {
            assert_eq!(pascal(&params[*index].name), *name, "{kind:?} parameter {index}");
        }
    }
    let built_in = AudioEffectKind::ALL
        .iter()
        .filter(|kind| **kind != AudioEffectKind::Custom)
        .count();
    assert_eq!(covered, built_in, "one parameter enum per built-in kind");
}
