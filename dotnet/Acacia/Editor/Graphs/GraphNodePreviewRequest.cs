using Acacia.Engine;

namespace Acacia.Editor.Graphs;

public sealed record GraphNodePreviewRequest
{
    public GraphSessionId Session { get; init; } = GraphSessionId.Nil;

    public AssetId AssetId { get; init; }

    public NodeId Node { get; init; } = NodeId.Nil;

    public string NodeKind { get; init; } = string.Empty;
}
