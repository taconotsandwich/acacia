namespace Acacia.Editor.Graphs;

public sealed record GraphNodeLiveState
{
    public GraphLiveStatus Status { get; init; } = GraphLiveStatus.Inactive;

    public float? Progress { get; init; }

    public string? Value { get; init; }

    public string? Diagnostic { get; init; }
}
