namespace Acacia.Editor.Assets;

public static class AssetImporterRegistry
{
    public static IReadOnlyList<AssetImporterDescriptor> GetAll() =>
        EditorApi.Invoke<IReadOnlyList<AssetImporterDescriptor>>(
            RouteIds.EDITOR_SESSION_ASSET_IMPORTER_REGISTRY_GET_IMPORTERS
        );
}
