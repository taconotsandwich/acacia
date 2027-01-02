//! One enum per built-in effect kind naming the index of each parameter,
//! the twin of C#'s `Audio*Param` enums. A script passes `param as usize`
//! to `set_effect_param` and `effect_param`; the order is the effect's
//! [`AudioEffectKind::params`](super::AudioEffectKind::params) table.

/// The parameters of a low pass effect, by index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AudioLowPassParam {
    Cutoff = 0,
    Q = 1,
}

/// The parameters of a high pass effect, by index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AudioHighPassParam {
    Cutoff = 0,
    Q = 1,
}

/// The parameters of a band pass effect, by index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AudioBandPassParam {
    Cutoff = 0,
    Q = 1,
}

/// The parameters of a notch effect, by index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AudioNotchParam {
    Cutoff = 0,
    Q = 1,
}

/// The parameters of a low shelf effect, by index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AudioLowShelfParam {
    Cutoff = 0,
    GainDb = 1,
}

/// The parameters of a high shelf effect, by index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AudioHighShelfParam {
    Cutoff = 0,
    GainDb = 1,
}

/// The parameters of a peaking effect, by index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AudioPeakingParam {
    Cutoff = 0,
    Q = 1,
    GainDb = 2,
}

/// The parameters of a gain effect, by index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AudioGainParam {
    GainDb = 0,
}

/// The parameters of a pan effect, by index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AudioPanParam {
    Pan = 0,
}

/// The parameters of a delay effect, by index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AudioDelayParam {
    TimeMs = 0,
    Feedback = 1,
    Mix = 2,
}

/// The parameters of a compressor effect, by index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AudioCompressorParam {
    ThresholdDb = 0,
    Ratio = 1,
    AttackMs = 2,
    ReleaseMs = 3,
    MakeupDb = 4,
}

/// The parameters of a limiter effect, by index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AudioLimiterParam {
    CeilingDb = 0,
    LookaheadMs = 1,
    ReleaseMs = 2,
}

/// The parameters of a gate effect, by index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AudioGateParam {
    ThresholdDb = 0,
    AttackMs = 1,
    ReleaseMs = 2,
    HoldMs = 3,
}

/// The parameters of a reverb effect, by index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AudioReverbParam {
    RoomSize = 0,
    Damping = 1,
    PreDelayMs = 2,
    Mix = 3,
    DecaySeconds = 4,
}

/// The parameters of a convolution reverb effect, by index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AudioConvolutionReverbParam {
    Mix = 0,
    GainDb = 1,
}

/// The parameters of a eq effect, by index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AudioEqParam {
    LowFrequency = 0,
    LowQ = 1,
    LowGainDb = 2,
    LowMidFrequency = 3,
    LowMidQ = 4,
    LowMidGainDb = 5,
    HighMidFrequency = 6,
    HighMidQ = 7,
    HighMidGainDb = 8,
    HighFrequency = 9,
    HighQ = 10,
    HighGainDb = 11,
    SubFrequency = 12,
    SubQ = 13,
    SubGainDb = 14,
    AirFrequency = 15,
    AirQ = 16,
    AirGainDb = 17,
}

/// The parameters of a chorus effect, by index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AudioChorusParam {
    RateHz = 0,
    DepthMs = 1,
    DelayMs = 2,
    Feedback = 3,
    Mix = 4,
}

/// The parameters of a flanger effect, by index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AudioFlangerParam {
    RateHz = 0,
    DepthMs = 1,
    DelayMs = 2,
    Feedback = 3,
    Mix = 4,
}

/// The parameters of a phaser effect, by index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AudioPhaserParam {
    RateHz = 0,
    LowHz = 1,
    HighHz = 2,
    Feedback = 3,
    Mix = 4,
}

/// The parameters of a tremolo effect, by index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AudioTremoloParam {
    RateHz = 0,
    Depth = 1,
}

/// The parameters of a distortion effect, by index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AudioDistortionParam {
    DriveDb = 0,
    Mix = 1,
    OutputDb = 2,
}

/// The parameters of a bitcrusher effect, by index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AudioBitcrusherParam {
    Bits = 0,
    Downsample = 1,
    Mix = 2,
}

/// The parameters of a pitch shift effect, by index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AudioPitchShiftParam {
    Semitones = 0,
    Mix = 1,
}

/// The parameters of a normalize effect, by index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AudioNormalizeParam {
    FadeMs = 0,
    Threshold = 1,
    MaxGain = 2,
}

/// The parameters of a multiband dynamics effect, by index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AudioMultibandDynamicsParam {
    LowCrossoverHz = 0,
    HighCrossoverHz = 1,
    LowUpperThresholdDb = 2,
    LowUpperRatio = 3,
    LowLowerThresholdDb = 4,
    LowLowerRatio = 5,
    LowAttackMs = 6,
    LowReleaseMs = 7,
    LowGainDb = 8,
    MidUpperThresholdDb = 9,
    MidUpperRatio = 10,
    MidLowerThresholdDb = 11,
    MidLowerRatio = 12,
    MidAttackMs = 13,
    MidReleaseMs = 14,
    MidGainDb = 15,
    HighUpperThresholdDb = 16,
    HighUpperRatio = 17,
    HighLowerThresholdDb = 18,
    HighLowerRatio = 19,
    HighAttackMs = 20,
    HighReleaseMs = 21,
    HighGainDb = 22,
    LookaheadMs = 23,
    TopCrossoverHz = 24,
    TopUpperThresholdDb = 25,
    TopUpperRatio = 26,
    TopLowerThresholdDb = 27,
    TopLowerRatio = 28,
    TopAttackMs = 29,
    TopReleaseMs = 30,
    TopGainDb = 31,
    TopMix = 32,
}

/// The parameters of a harmonizer effect, by index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AudioHarmonizerParam {
    Voice1Semitones = 0,
    Voice1Level = 1,
    Voice2Semitones = 2,
    Voice2Level = 3,
    Mix = 4,
}

#[cfg(test)]
#[path = "../tests/effects/params.rs"]
mod tests;
