using Acacia.Engine;

namespace Acacia.Editor.Graphs;

public sealed record GraphLiveRecord
{
    /// <summary>The running node this record is about.</summary>
    public NodeId Entity { get; init; }

    public GraphLiveRevision? GraphRevision { get; init; }

    public ulong? Execution { get; init; }

    public GraphNodeId? SourceNode { get; init; }

    public byte[] Payload { get; init; } = Array.Empty<byte>();
}
