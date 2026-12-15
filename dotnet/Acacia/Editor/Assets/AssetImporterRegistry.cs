using Acacia.Engine.Rendering;

namespace Acacia.Editor.Assets;

public static class AssetImporterRegistry
{
    public static IReadOnlyList<AssetImporterDescriptor> GetImporters() =>
        EditorApi.Invoke<IReadOnlyList<AssetImporterDescriptor>>(
            EditorRoutes.ASSETS_ASSET_IMPORTER_REGISTRY_GET_IMPORTERS
        );
}
