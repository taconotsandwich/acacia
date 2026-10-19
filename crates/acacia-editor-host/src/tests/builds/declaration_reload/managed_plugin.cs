using Acacia.Editor;
using Acacia.Editor.Authoring;
using Acacia.Editor.Inspection;
using Acacia.Editor.Windows;
using Acacia.Engine;

namespace Reload;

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
    }

    public override void OnDisable(EditorPluginContext editor) { }
}

public sealed partial class ReloadComponent : AcaciaScript
{
    public float Speed;
}

public sealed class FirstEditor : ComponentEditor<ReloadComponent>
{
}
