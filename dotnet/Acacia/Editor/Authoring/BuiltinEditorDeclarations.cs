using Acacia.Editor.Inspection;
using Acacia.Editor.Windows;
using Acacia.Engine;

namespace Acacia.Editor.Authoring;

internal static class BuiltinEditorDeclarations
{
    public static void RegisterDefaults()
    {
        RegisterCreate(
            "acacia.create.general",
            "Create/General Node",
            "General Node",
            NodeDimension.General,
            "document",
            0
        );
        RegisterCreate("acacia.create.node2d", "Create/Node2D", "Node2D", NodeDimension.D2, "rectangle-group", 10);
        RegisterCreate("acacia.create.node3d", "Create/Node3D", "Node3D", NodeDimension.D3, "cube", 20);
        RegisterCreate(
            "acacia.create.camera2d",
            "Create/Camera2D",
            "Camera2D",
            NodeDimension.D2,
            "photo",
            30,
            ComponentTypes.Camera2D
        );
        RegisterCreate(
            "acacia.create.camera3d",
            "Create/Camera3D",
            "Camera3D",
            NodeDimension.D3,
            "photo",
            40,
            ComponentTypes.Camera3D
        );
        // Lights exist as full 3D components (dogfood finding E9: asymmetric with
        // Camera3D, which had a Create entry while lights did not).
        RegisterCreate(
            "acacia.create.directionallight3d",
            "Create/Light/Directional Light",
            "Directional Light",
            NodeDimension.D3,
            "light-bulb",
            50,
            ComponentTypes.DirectionalLight3D
        );
        RegisterCreate(
            "acacia.create.pointlight3d",
            "Create/Light/Point Light",
            "Point Light",
            NodeDimension.D3,
            "light-bulb",
            60,
            ComponentTypes.PointLight3D
        );
        RegisterCreate(
            "acacia.create.spotlight3d",
            "Create/Light/Spot Light",
            "Spot Light",
            NodeDimension.D3,
            "light-bulb",
            70,
            ComponentTypes.SpotLight3D
        );
        RegisterCreate(
            "acacia.create.ui.panel",
            "Create/UI/Panel",
            "Panel",
            NodeDimension.General,
            "rectangle-group",
            100,
            ComponentTypes.UICanvas
        );
        RegisterCreate(
            "acacia.create.ui.button",
            "Create/UI/Button",
            "Button",
            NodeDimension.General,
            "rectangle-group",
            110,
            ComponentTypes.UICanvas
        );
        RegisterCreate(
            "acacia.create.ui.label",
            "Create/UI/Label",
            "Label",
            NodeDimension.General,
            "document-text",
            120,
            ComponentTypes.UICanvas
        );
        RegisterCreate(
            "acacia.create.ui.image",
            "Create/UI/Image",
            "Image",
            NodeDimension.General,
            "photo",
            130,
            ComponentTypes.UICanvas
        );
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
            $"Acacia managed editor: {commandCount} command(s), {nodeEntryCount} node-creation entr"
                + (nodeEntryCount == 1 ? "y" : "ies")
                + " registered."
        );
    }

    private static void RegisterCreate(
        string id,
        string menuPath,
        string displayName,
        NodeDimension dimension,
        string iconId,
        int order,
        params ComponentTypeRef[] components
    )
    {
        var placement = dimension switch
        {
            NodeDimension.D2 => NodeCreationPlacement.Transform2D,
            NodeDimension.D3 => NodeCreationPlacement.Transform3D,
            _ => NodeCreationPlacement.None,
        };
        EditorCreateMenu.Register(
            new NodeCreationDescriptor(id, menuPath, displayName, dimension, components, iconId, order, placement)
        );
    }
}
