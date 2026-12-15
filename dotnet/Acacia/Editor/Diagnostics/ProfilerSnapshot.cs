namespace Acacia.Editor.Diagnostics;

public sealed record ProfilerSnapshot(
    ProfilerTarget Target,
    IReadOnlyList<ProfilerFrameSummary> Summaries,
    ProfilerFrame? SelectedFrame
);
