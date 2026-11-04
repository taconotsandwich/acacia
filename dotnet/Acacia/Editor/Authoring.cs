using System.Reflection;
using Acacia.Editor.Assets;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;
using Acacia.Engine;

namespace Acacia.Editor.Authoring;

[Flags]
public enum EditorTargetDimensions
{
    None = 0,
    General = 1,
    D2 = 2,
    D3 = 4,
    All = General | D2 | D3,
}

public enum NodeCreationPlacement
{
    None,
    Transform2D,
    Transform3D,
}

public sealed record NodeCreationDescriptor(
    string Id,
    string MenuPath,
    string DisplayName,
    NodeDimension Dimension,
    IReadOnlyList<ComponentTypeRef> Components,
    string IconId,
    int Order,
    NodeCreationPlacement Placement = NodeCreationPlacement.None,
    string? CommandId = null);

/// <summary>
/// A viewport tool a plugin adds to the toolbar, as its
/// <see cref="EditorToolAttribute"/> declares it. <paramref name="Icon"/> is a
/// project asset path such as <c>assets/icons/paint.png</c>, as a script icon
/// is given. <paramref name="ComponentTarget"/> is the descriptor key of the
/// component the tool works on, such as <c>acacia.render3d.Camera3D</c>. The
/// built-in tools (<c>select</c>, <c>move</c>, <c>rotate</c>, <c>scale</c>)
/// belong to the editor and are not declared.
/// </summary>
public sealed record EditorToolDescriptor(
    string Id,
    string DisplayName,
    EditorTargetDimensions Dimensions,
    string Icon,
    int Order,
    string? ComponentTarget = null)
{
    internal bool Engine { get; init; }
}

public static class EditorCreateMenu
{
    public static void Register(NodeCreationDescriptor descriptor) =>
        EditorApi.Invoke(EditorRoutes.AUTHORING_EDITOR_CREATE_MENU_REGISTER, EditorApi.Arg("descriptor", descriptor));

    public static IReadOnlyList<NodeCreationDescriptor> GetNodeEntries() =>
        EditorApi.Invoke<IReadOnlyList<NodeCreationDescriptor>>(EditorRoutes.AUTHORING_EDITOR_CREATE_MENU_GET_NODE_ENTRIES);
}

public static class EditorTools
{
    // Tools are declared with [EditorTool]; the declaration table registers them.
    internal static void Register(EditorToolDescriptor descriptor) =>
        EditorApi.Invoke(EditorRoutes.AUTHORING_EDITOR_TOOLS_REGISTER, EditorApi.Arg("descriptor", descriptor));

    public static IReadOnlyList<EditorToolDescriptor> GetRegisteredTools() =>
        EditorApi.Invoke<IReadOnlyList<EditorToolDescriptor>>(EditorRoutes.AUTHORING_EDITOR_TOOLS_GET_REGISTERED_TOOLS);

    /// <summary>
    /// Make the declared tool <typeparamref name="TTool"/> the active viewport
    /// tool. Its OnActivated runs before the next frame; a tool whose
    /// component target the selection does not hold is refused.
    /// </summary>
    public static void SetActive<TTool>()
        where TTool : EditorTool
    {
        var attribute = typeof(TTool).GetCustomAttribute<EditorToolAttribute>()
            ?? throw new ArgumentException(
                $"'{typeof(TTool).FullName}' has no [EditorTool] attribute, so it is not a declared tool.");
        SetActive(new ViewportTool(attribute.Id));
    }

    /// <summary>Make <paramref name="tool"/>, a built-in or declared tool, the active viewport tool.</summary>
    public static void SetActive(ViewportTool tool) =>
        EditorApi.Invoke(EditorRoutes.AUTHORING_EDITOR_TOOLS_SET_ACTIVE, EditorApi.Arg("tool", tool.Id));
}

public static class BuiltinEditorDeclarations
{
    public static void RegisterDefaults()
    {
        RegisterCreate("acacia.create.general", "Create/General Node", "General Node", NodeDimension.General, "document", 0);
        RegisterCreate("acacia.create.node2d", "Create/Node2D", "Node2D", NodeDimension.D2, "rectangle-group", 10);
        RegisterCreate("acacia.create.node3d", "Create/Node3D", "Node3D", NodeDimension.D3, "cube", 20);
        RegisterCreate(
            "acacia.create.camera2d",
            "Create/Camera2D",
            "Camera2D",
            NodeDimension.D2,
            "photo",
            30,
            new ComponentTypeRef("Camera2D", "Camera2D"));
        RegisterCreate(
            "acacia.create.camera3d",
            "Create/Camera3D",
            "Camera3D",
            NodeDimension.D3,
            "photo",
            40,
            new ComponentTypeRef("Camera3D", "Camera3D"));
        // Lights exist as full 3D components (dogfood finding E9: asymmetric with
        // Camera3D, which had a Create entry while lights did not).
        RegisterCreate(
            "acacia.create.directionallight3d",
            "Create/Light/Directional Light",
            "Directional Light",
            NodeDimension.D3,
            "light-bulb",
            50,
            new ComponentTypeRef("DirectionalLight3D", "DirectionalLight3D"));
        RegisterCreate(
            "acacia.create.pointlight3d",
            "Create/Light/Point Light",
            "Point Light",
            NodeDimension.D3,
            "light-bulb",
            60,
            new ComponentTypeRef("PointLight3D", "PointLight3D"));
        RegisterCreate(
            "acacia.create.spotlight3d",
            "Create/Light/Spot Light",
            "Spot Light",
            NodeDimension.D3,
            "light-bulb",
            70,
            new ComponentTypeRef("SpotLight3D", "SpotLight3D"));
        RegisterCreate(
            "acacia.create.ui.panel",
            "Create/UI/Panel",
            "Panel",
            NodeDimension.General,
            "rectangle-group",
            100,
            new ComponentTypeRef("UICanvas", "UICanvas"));
        RegisterCreate(
            "acacia.create.ui.button",
            "Create/UI/Button",
            "Button",
            NodeDimension.General,
            "rectangle-group",
            110,
            new ComponentTypeRef("UICanvas", "UICanvas"));
        RegisterCreate(
            "acacia.create.ui.label",
            "Create/UI/Label",
            "Label",
            NodeDimension.General,
            "document-text",
            120,
            new ComponentTypeRef("UICanvas", "UICanvas"));
        RegisterCreate(
            "acacia.create.ui.image",
            "Create/UI/Image",
            "Image",
            NodeDimension.General,
            "photo",
            130,
            new ComponentTypeRef("UICanvas", "UICanvas"));
    }

    // Default Managed-menu content (dogfood finding E23): the extensibility
    // mechanism (EditorCommands menu items) was fully wired but had
    // nothing registered, leaving the Managed menu permanently empty. This
    // command is fully self-contained (queries the same in-process
    // registries RegisterDefaults populates) so it always succeeds, including
    // in a fresh project that has never run Build Scripts.
    [MenuItem("Managed/Show Managed Editor Info")]
    private static void ShowManagedEditorInfo()
    {
        var commandCount = EditorCommands.GetRegisteredCommands().Count;
        var nodeEntryCount = EditorCreateMenu.GetNodeEntries().Count;
        Console.WriteLine(
            $"Acacia managed editor: {commandCount} command(s), {nodeEntryCount} node-creation entr" +
            (nodeEntryCount == 1 ? "y" : "ies") + " registered.");
    }

    private static void RegisterCreate(
        string id,
        string menuPath,
        string displayName,
        NodeDimension dimension,
        string iconId,
        int order,
        params ComponentTypeRef[] components)
    {
        EditorCreateMenu.Register(new NodeCreationDescriptor(
            id,
            menuPath,
            displayName,
            dimension,
            components,
            iconId,
            order));
    }
}

/// <summary>
/// An action offered on assets. <paramref name="CommandId"/> names the command
/// an <c>[MenuItem("Assets/...")]</c> runs; it is null for an action
/// registered with its own handler.
/// </summary>
public sealed record AssetActionDescriptor(
    string Id,
    string MenuPath,
    string DisplayName,
    IReadOnlyList<string> Extensions,
    string IconId,
    int Order,
    string? CommandId = null);

public sealed record AssetActionContext(
    string ActionId,
    AssetId Asset,
    string Path,
    IReadOnlyDictionary<string, string> Arguments);

/// <param name="Id">Names this provider in every call the editor makes to it.</param>
/// <param name="DisplayName">The name the preview panel shows for this provider.</param>
/// <param name="Extensions">The source file extensions this provider previews, with their dot.</param>
/// <param name="Order">The lowest order wins an asset several providers preview.</param>
/// <param name="DataTypes">
/// The data types this provider previews. Every data asset has the same
/// extension, so its data type is what chooses a provider.
/// </param>
public sealed record AssetPreviewProviderDescriptor(
    string Id,
    string DisplayName,
    IReadOnlyList<string> Extensions,
    int Order,
    IReadOnlyList<string>? DataTypes = null);

/// <summary>The asset a provider is asked to preview.</summary>
/// <param name="Id">The asset's id in the project.</param>
/// <param name="Path">The asset's path in the project.</param>
/// <param name="Kind">The asset's kind.</param>
/// <param name="DataType">The data type of a data asset, and null for a source file.</param>
/// <param name="Revision">Changes when the asset is imported again.</param>
public sealed record AssetPreviewAsset(string Id, string Path, string Kind, string? DataType, string Revision);

/// <summary>One preview to open.</summary>
/// <param name="Request">Names this preview in every later call and answer. It is never reused.</param>
/// <param name="Project">The open project's root directory.</param>
/// <param name="Asset">The asset to preview.</param>
public sealed record AssetPreviewRequest(ulong Request, string Project, AssetPreviewAsset Asset);

public enum AssetPreviewState
{
    /// <summary>Not done yet: the editor polls on every tick.</summary>
    Pending,

    /// <summary>Done: the panel shows the answer's text. An empty detail shows the provider's name instead.</summary>
    Ready,
}

/// <summary>
/// A provider's answer about one preview. A provider working in the background
/// may name a preview it was told to release: the editor does not show that
/// one, and releases it again.
/// </summary>
public sealed record AssetPreviewAnswer(
    ulong Request,
    AssetPreviewState State,
    string Detail = "",
    string Message = "")
{
    public static AssetPreviewAnswer Pending(ulong request) => new(request, AssetPreviewState.Pending);

    public static AssetPreviewAnswer Ready(ulong request, string detail = "", string message = "") =>
        new(request, AssetPreviewState.Ready, detail, message);
}

/// <summary>
/// Previews assets in the Asset Preview panel. Every call runs on the editor's
/// session thread and must not block: start long work in <see cref="Open"/> and
/// report it from <see cref="Poll"/>. What a call throws shows in the panel.
/// </summary>
public abstract class AssetPreviewProvider
{
    public abstract AssetPreviewProviderDescriptor Descriptor { get; }

    /// <summary>Start previewing an asset. The editor holds one preview at a time and releases the last one first.</summary>
    public abstract AssetPreviewAnswer Open(AssetPreviewRequest request);

    /// <summary>Report how far the preview <paramref name="request"/> has come, on each tick while it is pending.</summary>
    public abstract AssetPreviewAnswer Poll(ulong request);

    /// <summary>
    /// Free what the preview <paramref name="request"/> holds. The asset changed,
    /// the panel closed, the project closed or this code is reloading. It may
    /// have failed or been released already.
    /// </summary>
    public abstract void Release(ulong request);
}

public static class AssetActionRegistry
{
    public static void Register(AssetActionDescriptor descriptor, Action<AssetActionContext> handler) =>
        EditorApi.Invoke(
            EditorRoutes.AUTHORING_ASSET_ACTION_REGISTRY_REGISTER,
            EditorApi.Arg("descriptor", descriptor),
            EditorApi.Arg("handler", handler));

    public static void Execute(AssetActionContext context) =>
        EditorApi.Invoke(EditorRoutes.AUTHORING_ASSET_ACTION_REGISTRY_EXECUTE, EditorApi.Arg("context", context));

    public static IReadOnlyList<AssetActionDescriptor> GetRegisteredActions() =>
        EditorApi.Invoke<IReadOnlyList<AssetActionDescriptor>>(EditorRoutes.AUTHORING_ASSET_ACTION_REGISTRY_GET_REGISTERED_ACTIONS);
}

public static class AssetPreviewProviderRegistry
{
    public static void Register<TProvider>(Func<TProvider> factory)
        where TProvider : AssetPreviewProvider =>
        EditorApi.Invoke(
            EditorRoutes.AUTHORING_ASSET_PREVIEW_PROVIDER_REGISTRY_REGISTER,
            EditorApi.Arg("providerType", typeof(TProvider)),
            EditorApi.Arg("factory", factory));

    public static IReadOnlyList<AssetPreviewProviderDescriptor> GetRegisteredProviders() =>
        EditorApi.Invoke<IReadOnlyList<AssetPreviewProviderDescriptor>>(EditorRoutes.AUTHORING_ASSET_PREVIEW_PROVIDER_REGISTRY_GET_REGISTERED_PROVIDERS);
}
