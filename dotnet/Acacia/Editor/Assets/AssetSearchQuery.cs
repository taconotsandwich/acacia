namespace Acacia.Editor.Assets;

public sealed record AssetSearchQuery(
    string? Text = null,
    string? Folder = null,
    string? TypeName = null,
    IReadOnlyList<string>? Labels = null
);
