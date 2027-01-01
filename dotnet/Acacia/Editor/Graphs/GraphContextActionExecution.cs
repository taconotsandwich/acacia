using Acacia.Engine;

namespace Acacia.Editor.Graphs;

public sealed record GraphContextActionExecution
{
    public GraphEditOutcome? Edit { get; init; }

    public AssetId? OpenAsset { get; init; }

    public (GraphId Graph, GraphNodeId Node)? RevealNode { get; init; }

    public string? Message { get; init; }
}
