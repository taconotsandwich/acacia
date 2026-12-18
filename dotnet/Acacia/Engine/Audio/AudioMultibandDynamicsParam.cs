namespace Acacia.Engine.Audio;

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
