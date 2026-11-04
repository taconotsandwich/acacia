namespace Acacia.Engine;

public enum AudioEffectType : byte
{
    LowPass = 0,
    HighPass = 1,
    BandPass = 2,
    Notch = 3,
    LowShelf = 4,
    HighShelf = 5,
    Peaking = 6,
    Gain = 7,
    Pan = 8,
    Delay = 9,
    Compressor = 10,
    Limiter = 11,
    Gate = 12,
    Reverb = 13,
    ConvolutionReverb = 14,
    Eq = 15,
    Chorus = 16,
    Flanger = 17,
    Phaser = 18,
    Tremolo = 19,
    Distortion = 20,
    Bitcrusher = 21,
    PitchShift = 22,
    Normalize = 23,
    /// <summary>An effect a Rust script inserted. Managed scripts read, tune, bypass and remove it,
    /// but cannot add one: an effect implementation cannot cross the C ABI.</summary>
    Custom = 24,
    MultibandDynamics = 25,
    Harmonizer = 26,
}

public enum AudioLowPassParam
{
    Cutoff = 0,
    Q = 1,
}

public enum AudioHighPassParam
{
    Cutoff = 0,
    Q = 1,
}

public enum AudioBandPassParam
{
    Cutoff = 0,
    Q = 1,
}

public enum AudioNotchParam
{
    Cutoff = 0,
    Q = 1,
}

public enum AudioLowShelfParam
{
    Cutoff = 0,
    GainDb = 1,
}

public enum AudioHighShelfParam
{
    Cutoff = 0,
    GainDb = 1,
}

public enum AudioPeakingParam
{
    Cutoff = 0,
    Q = 1,
    GainDb = 2,
}

public enum AudioGainParam
{
    GainDb = 0,
}

public enum AudioPanParam
{
    Pan = 0,
}

public enum AudioDelayParam
{
    TimeMs = 0,
    Feedback = 1,
    Mix = 2,
}

public enum AudioCompressorParam
{
    ThresholdDb = 0,
    Ratio = 1,
    AttackMs = 2,
    ReleaseMs = 3,
    MakeupDb = 4,
}

public enum AudioLimiterParam
{
    CeilingDb = 0,
    LookaheadMs = 1,
    ReleaseMs = 2,
}

public enum AudioGateParam
{
    ThresholdDb = 0,
    AttackMs = 1,
    ReleaseMs = 2,
    HoldMs = 3,
}

public enum AudioReverbParam
{
    RoomSize = 0,
    Damping = 1,
    PreDelayMs = 2,
    Mix = 3,
    DecaySeconds = 4,
}

public enum AudioConvolutionReverbParam
{
    Mix = 0,
    GainDb = 1,
}

public enum AudioEqParam
{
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

public enum AudioChorusParam
{
    RateHz = 0,
    DepthMs = 1,
    DelayMs = 2,
    Feedback = 3,
    Mix = 4,
}

public enum AudioFlangerParam
{
    RateHz = 0,
    DepthMs = 1,
    DelayMs = 2,
    Feedback = 3,
    Mix = 4,
}

public enum AudioPhaserParam
{
    RateHz = 0,
    LowHz = 1,
    HighHz = 2,
    Feedback = 3,
    Mix = 4,
}

public enum AudioTremoloParam
{
    RateHz = 0,
    Depth = 1,
}

public enum AudioDistortionParam
{
    DriveDb = 0,
    Mix = 1,
    OutputDb = 2,
}

public enum AudioBitcrusherParam
{
    Bits = 0,
    Downsample = 1,
    Mix = 2,
}

public enum AudioPitchShiftParam
{
    Semitones = 0,
    Mix = 1,
}

public enum AudioNormalizeParam
{
    FadeMs = 0,
    Threshold = 1,
    MaxGain = 2,
}

/// <summary>Three linked-channel bands, and a fourth above them while TopMix is above zero.
/// Ratios above one compress; below one expand. Crossovers are sorted for processing, and the
/// top crossover stays at or above the high one. Each lower threshold is limited to its upper
/// threshold. Dynamics gain is bounded to -96..36 dB before band gain; times settle to within 0.1%.</summary>
public enum AudioMultibandDynamicsParam
{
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

public enum AudioHarmonizerParam
{
    Voice1Semitones = 0,
    Voice1Level = 1,
    Voice2Semitones = 2,
    Voice2Level = 3,
    Mix = 4,
}
