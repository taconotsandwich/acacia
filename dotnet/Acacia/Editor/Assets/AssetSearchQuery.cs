using Acacia.Engine.Rendering;

namespace Acacia.Editor.Assets;

public sealed record AssetSearchQuery(
    string Text,
    string? Folder = null,
    string? TypeName = null,
    IReadOnlyList<string>? Labels = null
);
