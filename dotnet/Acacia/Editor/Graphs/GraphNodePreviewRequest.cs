using Acacia.Engine;

namespace Acacia.Editor.Graphs;

public sealed record GraphNodePreviewRequest
{
    public GraphSessionId Session { get; init; }

    public AssetId AssetId { get; init; }

    public GraphNodeId Node { get; init; }

    public string NodeKind { get; init; } = string.Empty;
}
