namespace Acacia.Engine;

internal sealed record AudioBeatInspection(
    double Bpm,
    double Beat,
    byte Numerator,
    byte Denominator,
    ushort TicksPerQuarterNote,
    ulong OriginSample,
    IReadOnlyList<AudioTempoSegmentInspection> TempoMap
);
