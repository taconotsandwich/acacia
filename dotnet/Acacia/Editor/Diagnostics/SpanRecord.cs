namespace Acacia.Editor.Diagnostics;

public sealed record SpanRecord(string Name, double StartUs, double DurationUs, int Depth, ulong ThreadId);
