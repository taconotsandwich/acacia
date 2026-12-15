namespace Acacia.Editor.Diagnostics;

public sealed record ProfilerFrameSummary(
    ulong FrameNumber,
    double TotalUs);
