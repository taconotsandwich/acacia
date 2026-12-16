using Acacia.Engine;

namespace Acacia.Editor.Assets;

public sealed record AssetInfo(
    AssetId Id,
    string Name,
    string Path,
    string TypeName,
    IReadOnlyList<string> Labels,
    AssetState State
);
