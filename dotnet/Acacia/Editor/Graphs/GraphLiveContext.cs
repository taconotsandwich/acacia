using Acacia.Engine;

namespace Acacia.Editor.Graphs;

public sealed record GraphLiveContext
{
    public AssetId AssetId { get; init; }

    public GraphDocument Document { get; init; } = new();
}
