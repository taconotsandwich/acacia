using Acacia.Engine;

namespace Acacia.Editor.Assets;

public sealed record AssetChangeEvent(
    AssetChangeKind Kind,
    AssetId Asset,
    string Path,
    string? OldPath);
