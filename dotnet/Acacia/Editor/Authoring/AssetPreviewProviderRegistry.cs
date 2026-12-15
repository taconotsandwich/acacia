using Acacia.Editor.Assets;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;
using Acacia.Engine;

namespace Acacia.Editor.Authoring;

public static class AssetPreviewProviderRegistry
{
    public static void Register<TProvider>(Func<TProvider> factory)
        where TProvider : AssetPreviewProvider =>
        EditorApi.Invoke(
            EditorRoutes.AUTHORING_ASSET_PREVIEW_PROVIDER_REGISTRY_REGISTER,
            EditorApi.Arg("providerType", typeof(TProvider)),
            EditorApi.Arg("factory", factory)
        );

    public static IReadOnlyList<AssetPreviewProviderDescriptor> GetRegisteredProviders() =>
        EditorApi.Invoke<IReadOnlyList<AssetPreviewProviderDescriptor>>(
            EditorRoutes.AUTHORING_ASSET_PREVIEW_PROVIDER_REGISTRY_GET_REGISTERED_PROVIDERS
        );
}
