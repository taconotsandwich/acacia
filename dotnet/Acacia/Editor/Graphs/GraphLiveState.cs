using Acacia.Engine;

namespace Acacia.Editor.Graphs;

public sealed record GraphLiveState
{
    public bool Active { get; init; }

    public ulong Frame { get; init; }

    public IReadOnlyList<GraphLiveTarget> Targets { get; init; } = Array.Empty<GraphLiveTarget>();

    public NodeId? Target { get; init; }

    public NodeId? PinnedTarget { get; init; }

    public bool Stale { get; init; }

    public ulong? RunningRevision { get; init; }

    public ulong? AuthoredRevision { get; init; }

    public IReadOnlyDictionary<GraphNodeId, GraphNodeLiveState> Nodes { get; init; } =
        new Dictionary<GraphNodeId, GraphNodeLiveState>();

    public IReadOnlyDictionary<GraphEdgeId, GraphEdgeLiveState> Edges { get; init; } =
        new Dictionary<GraphEdgeId, GraphEdgeLiveState>();

    public string? Diagnostic { get; init; }

    public static GraphLiveState Inactive() => new();
}
