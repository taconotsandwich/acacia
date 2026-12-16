namespace Acacia.Engine;

internal readonly record struct FfiCallMetric(
    string Group,
    FfiCallMode Mode,
    string Name,
    ulong Count,
    TimeSpan TotalTime,
    TimeSpan MaxTime
);
