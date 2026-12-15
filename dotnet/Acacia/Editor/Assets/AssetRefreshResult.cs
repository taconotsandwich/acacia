using Acacia.Engine.Rendering;

namespace Acacia.Editor.Assets;

public sealed record AssetRefreshResult(
    int AssetCount,
    int StaleCount,
    int ImportedCount);
