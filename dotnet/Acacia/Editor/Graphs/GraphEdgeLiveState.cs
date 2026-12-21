namespace Acacia.Editor.Graphs;

public sealed record GraphEdgeLiveState
{
    public bool Active { get; init; }

    public float? Progress { get; init; }
}
