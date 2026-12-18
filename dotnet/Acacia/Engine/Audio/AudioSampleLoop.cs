namespace Acacia.Engine.Audio;

/// <summary>Source-frame sampler loop; End is exclusive. Kind preserves the WAV
/// type (0 forward, 1 alternating, 2 backward). Import alone does not enable looping.</summary>
public readonly record struct AudioSampleLoop(
    uint Id,
    uint Kind,
    ulong Start,
    ulong End,
    uint Fraction,
    uint PlayCount
);
