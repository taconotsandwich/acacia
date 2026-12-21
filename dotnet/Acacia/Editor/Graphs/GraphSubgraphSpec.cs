namespace Acacia.Editor.Graphs;

public sealed record GraphSubgraphSpec
{
    public string NodeKind { get; init; } = string.Empty;

    public string AssetProperty { get; init; } = string.Empty;
}
