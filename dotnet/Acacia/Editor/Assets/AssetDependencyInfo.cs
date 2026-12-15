using Acacia.Engine;

namespace Acacia.Editor.Assets;

public sealed record AssetDependencyInfo(
    AssetId Asset,
    IReadOnlyList<AssetId> DirectDependencies,
    IReadOnlyList<AssetId> ReferencedBy
);
