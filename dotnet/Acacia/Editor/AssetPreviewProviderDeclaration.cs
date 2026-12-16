namespace Acacia.Editor;

internal sealed record AssetPreviewProviderDeclaration(
    string Id,
    string DisplayName,
    IReadOnlyList<string> Extensions,
    IReadOnlyList<string> DataTypes,
    int Order
);
