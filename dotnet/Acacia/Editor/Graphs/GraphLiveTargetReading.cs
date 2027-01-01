using Acacia.Engine;

namespace Acacia.Editor.Graphs;

public sealed record GraphLiveTargetReading
{
    /// <summary>The running node this reading is about.</summary>
    public NodeId Entity { get; init; }

    public ulong? RunningRevision { get; init; }

    public bool Stale { get; init; }

    public IReadOnlyDictionary<GraphNodeId, GraphNodeLiveState> Nodes { get; init; } =
        new Dictionary<GraphNodeId, GraphNodeLiveState>();

    public IReadOnlyDictionary<GraphEdgeId, GraphEdgeLiveState> Edges { get; init; } =
        new Dictionary<GraphEdgeId, GraphEdgeLiveState>();

    public string? Diagnostic { get; init; }
}
