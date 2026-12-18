namespace Acacia.Engine.Audio;

public readonly record struct AudioSubdivisionEvent(
    Quantization Grid,
    uint Index,
    uint Bar,
    double Beat,
    double DspTime
);
