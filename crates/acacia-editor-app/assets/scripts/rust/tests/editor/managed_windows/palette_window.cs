using Acacia.Editor;
using Acacia.Editor.Windows;
using Acacia.Engine;
using Acacia.Engine.UI;

[EditorWindow("fixture.palette", Title = "Palette", Category = "Tools", Dock = DockArea.Right, Instances = EditorWindowInstances.Multiple)]
public sealed class PaletteWindow : EditorWindow
{
    protected override void CreateGUI(EditorGui gui)
    {
        gui.Load("assets/editor/Palette.html");
        gui.OnAction("palette-apply", action =>
        {
            if (action.Kind == UiActionKind.Click && gui.Presentation.TryFindElement("palette-status", out var status))
                gui.Presentation.TrySetText(status, "applied");
        });
        gui.OnAction("palette-new", action =>
        {
            if (action.Kind == UiActionKind.Click)
                EditorWindows.OpenNew<PaletteWindow>();
        });
    }
}
