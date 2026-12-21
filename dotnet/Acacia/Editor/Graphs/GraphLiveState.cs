namespace Acacia.Editor.Graphs;

public sealed record GraphLiveState
{
    public bool Active { get; init; }

    public ulong Frame { get; init; }

    public IReadOnlyList<GraphLiveTarget> Targets { get; init; } = Array.Empty<GraphLiveTarget>();

    public Guid? Target { get; init; }

    public Guid? PinnedTarget { get; init; }

    public bool Stale { get; init; }

    public ulong? RunningRevision { get; init; }

    public ulong? AuthoredRevision { get; init; }

    public IReadOnlyDictionary<NodeId, GraphNodeLiveState> Nodes { get; init; } =
        new Dictionary<NodeId, GraphNodeLiveState>();

    public IReadOnlyDictionary<EdgeId, GraphEdgeLiveState> Edges { get; init; } =
        new Dictionary<EdgeId, GraphEdgeLiveState>();

    public string? Diagnostic { get; init; }

    public static GraphLiveState Inactive() => new();
}
