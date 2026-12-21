using Acacia.Engine;

namespace Acacia.Editor.Graphs;

public sealed record GraphAssetValue
{
    public AssetId Asset { get; init; }

    public string? Expected { get; init; }
}
