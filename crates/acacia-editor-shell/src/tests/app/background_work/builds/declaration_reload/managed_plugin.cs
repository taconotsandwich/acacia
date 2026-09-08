using Acacia.Editor;
using Acacia.Editor.Authoring;
using Acacia.Editor.Inspection;
using Acacia.Editor.Windows;
using Acacia.Engine;

public sealed class ReloadPlugin : EditorPlugin
{
    public override void OnEnable(EditorPluginContext editor)
    {
        editor.Commands.Register(
            new CommandDescriptor("shell.reload.first", "First command", "Reload", ""),
            _ => System.IO.File.WriteAllText(MARKER_PATH, "First"));
        editor.Menus.Add(new MenuItemDescriptor("Reload/First command", "shell.reload.first", 0));
        editor.Creation.RegisterNode(new NodeCreationDescriptor(
            "shell.reload.first.node", "Create/First node", "First node", NodeDimension.General,
            System.Array.Empty<ComponentTypeRef>(), "plus", 0, NodeCreationPlacement.None));
        editor.Inspectors.Register(
            new InspectorEditorDescriptor("shell.reload.first.inspector",
                new ComponentTypeRef("ReloadComponent", "Reload Component"), "First inspector", 10),
            () => new ReloadInspector());
    }

    public override void OnDisable(EditorPluginContext editor) { }
}

public sealed class ReloadInspector : InspectorEditor
{
    public override void OnInspectorGUI(InspectorContext context) { }
}
