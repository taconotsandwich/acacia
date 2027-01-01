namespace Acacia.Editor.Assets;

public sealed record AssetImporterDescriptor(
    string Id,
    string Version,
    string Package,
    IReadOnlyList<string> Extensions
);
