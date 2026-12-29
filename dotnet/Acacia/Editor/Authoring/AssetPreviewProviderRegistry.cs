namespace Acacia.Editor.Authoring;

public static class AssetPreviewProviderRegistry
{
    public static IDisposable Register<TProvider>(Func<TProvider> factory)
        where TProvider : AssetPreviewProvider => EditorApi.NativeHost.Declarations.RegisterPreviewProvider(factory);

    public static IReadOnlyList<AssetPreviewProviderDescriptor> GetRegisteredProviders() =>
        EditorApi.Invoke<IReadOnlyList<AssetPreviewProviderDescriptor>>(
            RouteIds.EDITOR_WINDOW_ASSET_PREVIEW_PROVIDER_REGISTRY_GET_REGISTERED_PROVIDERS
        );
}
