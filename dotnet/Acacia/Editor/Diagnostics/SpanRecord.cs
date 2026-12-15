namespace Acacia.Editor.Diagnostics;

public sealed record SpanRecord(
    string Name,
    double StartUs,
    double DurationUs,
    uint Depth,
    ulong ThreadId);
