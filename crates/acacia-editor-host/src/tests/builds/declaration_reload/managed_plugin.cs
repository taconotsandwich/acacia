using Acacia.Editor;
using Acacia.Editor.Authoring;
using Acacia.Editor.Inspection;
using Acacia.Editor.Windows;
using Acacia.Engine;

public static class ReloadHooks
{
    [OnCodeInitializing]
    private static void Initialize()
    {
        EditorCommands.Register(
            new CommandDescriptor("shell.reload.first", "First command", "Reload", ""),
            _ => System.IO.File.WriteAllText(MARKER_PATH, "First"));
        EditorCommands.RegisterMenuItem(new MenuItemDescriptor("Reload/First command", "shell.reload.first", 0));
        EditorCreateMenu.Register(new NodeCreationDescriptor(
            "shell.reload.first.node", "Create/First node", "First node", NodeDimension.General,
            System.Array.Empty<ComponentTypeRef>(), "plus", 0, NodeCreationPlacement.None));
        InspectorEditorRegistry.Register(
            new InspectorEditorDescriptor("shell.reload.first.inspector",
                new ComponentTypeRef("ReloadComponent", "Reload Component"), "First inspector", 10),
            () => new ReloadInspector());
    }

    // STATIC_MENU_ITEM
}

public sealed class ReloadInspector : InspectorEditor
{
    public override void OnInspectorGUI(InspectorContext context) { }
}
