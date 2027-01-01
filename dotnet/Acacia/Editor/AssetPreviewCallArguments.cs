namespace Acacia.Editor;

internal sealed record AssetPreviewCallArguments(
    string Provider,
    ulong Request,
    string? Project = null,
    AssetPreviewCallAsset? Asset = null
);
