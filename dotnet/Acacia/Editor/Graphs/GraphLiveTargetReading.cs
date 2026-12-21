namespace Acacia.Editor.Graphs;

public sealed record GraphLiveTargetReading
{
    public Guid Entity { get; init; }

    public ulong? RunningRevision { get; init; }

    public bool Stale { get; init; }

    public IReadOnlyDictionary<NodeId, GraphNodeLiveState> Nodes { get; init; } =
        new Dictionary<NodeId, GraphNodeLiveState>();

    public IReadOnlyDictionary<EdgeId, GraphEdgeLiveState> Edges { get; init; } =
        new Dictionary<EdgeId, GraphEdgeLiveState>();

    public string? Diagnostic { get; init; }
}
