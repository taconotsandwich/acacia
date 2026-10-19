using Acacia.Editor;
using Acacia.Editor.Authoring;
using Acacia.Editor.Inspection;
using Acacia.Editor.Windows;
using Acacia.Engine;

namespace Reload;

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
    }

    // STATIC_MENU_ITEM
}

public sealed partial class ReloadComponent : AcaciaScript
{
    public float Speed;
}

public sealed class FirstEditor : ComponentEditor<ReloadComponent>
{
}
