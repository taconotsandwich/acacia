using Acacia.Editor.Authoring;

namespace Acacia.Editor;

internal sealed record AssetPreviewCallArguments(
    string Provider,
    ulong Request,
    string? Project = null,
    AssetPreviewAsset? Asset = null
);
