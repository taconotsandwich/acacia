namespace Acacia.Engine.Audio;

public readonly record struct AudioSubdivisionEvent(
    Quantization Quantization,
    uint Index,
    uint Bar,
    double Beat,
    ulong DspSample
);
