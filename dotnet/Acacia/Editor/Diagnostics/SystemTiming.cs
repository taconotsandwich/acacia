namespace Acacia.Editor.Diagnostics;

public sealed record SystemTiming(
    string Name,
    string Phase,
    double StartUs,
    double DurationUs,
    int ThreadIndex,
    bool Exclusive
);
