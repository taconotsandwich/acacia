using Acacia.Editor.Assets;
using Acacia.Editor.Viewports;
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
    NodeCreationPlacement Placement = NodeCreationPlacement.None);

public sealed record EditorToolDescriptor(
    string Id,
    string DisplayName,
    ViewportTool Tool,
    EditorTargetDimensions Dimensions,
    string IconId,
    int Order);

public static class EditorCreateMenu
{
    public static void Register(NodeCreationDescriptor descriptor) =>
        EditorApi.NotReady(EditorApi.Arg("descriptor", descriptor));

    public static IReadOnlyList<NodeCreationDescriptor> GetNodeEntries() =>
        EditorApi.NotReady<IReadOnlyList<NodeCreationDescriptor>>();
}

public static class EditorTools
{
    public static void Register(EditorToolDescriptor descriptor) =>
        EditorApi.NotReady(EditorApi.Arg("descriptor", descriptor));

    public static IReadOnlyList<EditorToolDescriptor> GetRegisteredTools() =>
        EditorApi.NotReady<IReadOnlyList<EditorToolDescriptor>>();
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
            new ComponentTypeRef("UIElement", "UIElement"));
        RegisterCreate(
            "acacia.create.ui.label",
            "Create/UI/Label",
            "Label",
            NodeDimension.General,
            "document-text",
            120,
            new ComponentTypeRef("UIElement", "UIElement"));
        RegisterCreate(
            "acacia.create.ui.image",
            "Create/UI/Image",
            "Image",
            NodeDimension.General,
            "photo",
            130,
            new ComponentTypeRef("UIElement", "UIElement"));

        EditorTools.Register(new EditorToolDescriptor(
            "acacia.tool.select",
            "Select",
            ViewportTool.View,
            EditorTargetDimensions.All,
            "select",
            0));
        EditorTools.Register(new EditorToolDescriptor(
            "acacia.tool.move",
            "Move",
            ViewportTool.Move,
            EditorTargetDimensions.D2 | EditorTargetDimensions.D3,
            "move",
            10));
        EditorTools.Register(new EditorToolDescriptor(
            "acacia.tool.rotate",
            "Rotate",
            ViewportTool.Rotate,
            EditorTargetDimensions.D2 | EditorTargetDimensions.D3,
            "rotate",
            20));
        EditorTools.Register(new EditorToolDescriptor(
            "acacia.tool.scale",
            "Scale",
            ViewportTool.Scale,
            EditorTargetDimensions.D2 | EditorTargetDimensions.D3,
            "scale",
            30));
        EditorTools.Register(new EditorToolDescriptor(
            "acacia.tool.rect",
            "Rect",
            ViewportTool.Rect,
            EditorTargetDimensions.General,
            "move",
            40));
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

public sealed record AssetActionDescriptor(
    string Id,
    string MenuPath,
    string DisplayName,
    IReadOnlyList<string> Extensions,
    string IconId,
    int Order);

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
        EditorApi.NotReady(
            EditorApi.Arg("descriptor", descriptor),
            EditorApi.Arg("handler", handler));

    public static void Execute(AssetActionContext context) =>
        EditorApi.NotReady(EditorApi.Arg("context", context));

    public static IReadOnlyList<AssetActionDescriptor> GetRegisteredActions() =>
        EditorApi.NotReady<IReadOnlyList<AssetActionDescriptor>>();
}

public static class AssetPreviewProviderRegistry
{
    public static void Register<TProvider>(Func<TProvider> factory)
        where TProvider : AssetPreviewProvider =>
        EditorApi.NotReady(
            EditorApi.Arg("providerType", typeof(TProvider)),
            EditorApi.Arg("factory", factory));

    public static IReadOnlyList<AssetPreviewProviderDescriptor> GetRegisteredProviders() =>
        EditorApi.NotReady<IReadOnlyList<AssetPreviewProviderDescriptor>>();
}
