namespace Acacia.Engine.Audio;

public readonly record struct AudioSubdivisionEvent(
    Quantization Quantization,
    int Index,
    int Bar,
    double Beat,
    ulong DspSample
);
