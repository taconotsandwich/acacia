using Acacia.Engine;

namespace Acacia.Editor.Graphs;

public sealed record GraphSubgraphDescriptor
{
    public AssetId AssetId { get; init; }

    public string Title { get; init; } = string.Empty;

    public string Category { get; init; } = string.Empty;

    public IReadOnlyList<GraphSubgraphPort> Ports { get; init; } = Array.Empty<GraphSubgraphPort>();
}
