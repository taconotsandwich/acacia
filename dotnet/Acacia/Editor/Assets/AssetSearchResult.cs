namespace Acacia.Editor.Assets;

public sealed record AssetSearchResult(IReadOnlyList<AssetInfo> Assets, int TotalCount);
