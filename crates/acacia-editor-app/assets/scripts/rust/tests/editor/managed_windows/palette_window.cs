using Acacia.Editor;
using Acacia.Editor.Windows;
using Acacia.Engine;
using Acacia.Engine.UI;

public static class PaletteFixture
{
    [OnCodeInitializing]
    private static void Initialize() =>
        EditorWindowRegistry.Register(
            new EditorWindowDescriptor("fixture.palette", "Palette", "Tools", DockArea.Right),
            () => new PaletteWindow());

}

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
    }
}
