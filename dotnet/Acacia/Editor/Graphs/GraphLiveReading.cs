namespace Acacia.Editor.Graphs;

public sealed record GraphLiveReading
{
    public ulong? AuthoredRevision { get; init; }

    public IReadOnlyList<GraphLiveTargetReading> Targets { get; init; } = Array.Empty<GraphLiveTargetReading>();
}
