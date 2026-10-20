using Acacia.Editor;
using Acacia.Editor.Windows;
using Acacia.Engine;
using Acacia.Engine.UI;

[EditorWindow("fixture.palette", Title = "Palette", Category = "Tools", Dock = DockArea.Right, Instances = EditorWindowInstances.Multiple)]
public sealed class PaletteWindow : EditorWindow
{
    private EditorGui? gui;

    public override void OnFocus() => gui!.RequestRepaint();

    protected override void CreateGUI(EditorGui gui)
    {
        this.gui = gui;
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
