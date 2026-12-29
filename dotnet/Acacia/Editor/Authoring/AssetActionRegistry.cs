namespace Acacia.Editor.Authoring;

public static class AssetActionRegistry
{
    public static IDisposable Register(AssetActionDescriptor descriptor, Action<AssetActionContext> handler) =>
        EditorApi.NativeHost.Declarations.RegisterAssetAction(descriptor, handler);

    public static void Execute(AssetActionContext context) =>
        EditorApi.Invoke(RouteIds.EDITOR_WINDOW_ASSET_ACTION_REGISTRY_EXECUTE, EditorApi.Arg("context", context));

    public static IReadOnlyList<AssetActionDescriptor> GetRegisteredActions() =>
        EditorApi.Invoke<IReadOnlyList<AssetActionDescriptor>>(
            RouteIds.EDITOR_WINDOW_ASSET_ACTION_REGISTRY_GET_REGISTERED_ACTIONS
        );
}
