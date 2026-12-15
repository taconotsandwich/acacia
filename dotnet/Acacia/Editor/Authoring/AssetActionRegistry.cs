using Acacia.Editor.Assets;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;
using Acacia.Engine;

namespace Acacia.Editor.Authoring;

public static class AssetActionRegistry
{
    public static void Register(AssetActionDescriptor descriptor, Action<AssetActionContext> handler) =>
        EditorApi.Invoke(
            EditorRoutes.AUTHORING_ASSET_ACTION_REGISTRY_REGISTER,
            EditorApi.Arg("descriptor", descriptor),
            EditorApi.Arg("handler", handler)
        );

    public static void Execute(AssetActionContext context) =>
        EditorApi.Invoke(EditorRoutes.AUTHORING_ASSET_ACTION_REGISTRY_EXECUTE, EditorApi.Arg("context", context));

    public static IReadOnlyList<AssetActionDescriptor> GetRegisteredActions() =>
        EditorApi.Invoke<IReadOnlyList<AssetActionDescriptor>>(
            EditorRoutes.AUTHORING_ASSET_ACTION_REGISTRY_GET_REGISTERED_ACTIONS
        );
}
