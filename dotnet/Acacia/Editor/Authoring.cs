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
    string? ComponentTarget = null);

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

        EditorCommands.Register(
            new CommandDescriptor(
                "acacia.managed.show-info",
                "Show Managed Editor Info",
                "Managed",
                "Prints the currently registered managed editor commands and node-creation entries to the console."),
            ShowManagedEditorInfo);
        EditorCommands.RegisterMenuItem(new MenuItemDescriptor(
            "Managed/Show Managed Editor Info",
            "acacia.managed.show-info",
            0));
    }

    // Default Managed-menu content (dogfood finding E23): the extensibility
    // mechanism (EditorCommands menu items) was fully wired but had
    // nothing registered, leaving the Managed menu permanently empty. This
    // command is fully self-contained (queries the same in-process
    // registries RegisterDefaults populates) so it always succeeds, including
    // in a fresh project that has never run Build Scripts.
    private static void ShowManagedEditorInfo(CommandContext context)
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

public sealed record AssetPreviewProviderDescriptor(
    string Id,
    string DisplayName,
    IReadOnlyList<string> Extensions,
    int Order);

public abstract class AssetPreviewProvider
{
    public abstract AssetPreviewProviderDescriptor Descriptor { get; }

    public abstract AssetPreview CreatePreview(AssetInfo asset);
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
