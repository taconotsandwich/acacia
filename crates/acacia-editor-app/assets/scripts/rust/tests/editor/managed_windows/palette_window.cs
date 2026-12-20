using Acacia.Editor;
using Acacia.Editor.Windows;
using Acacia.Engine;
using Acacia.Engine.UI;

[EditorWindow("fixture.palette", Title = "Palette", Category = "Tools", Dock = DockArea.Right, Instances = EditorWindowInstances.Multiple, Opens = new[] { "PaletteSwatch|acaciadata|0" })]
public sealed class PaletteWindow : EditorWindow
{
    private EditorGui? gui;

    public override void OnFocus() => gui!.RequestRepaint();

    protected override void OnAssetOpened(string assetId, string path)
    {
        gui!.Load(path.Replace(".acaciadata", ".html"));
        gui.RequestRepaint();
        UIPresentation presentation;
        try { presentation = gui.Presentation; }
        catch (InvalidOperationException) { return; }
        if (presentation.TryFindElement("swatch-status", out var status))
            presentation.TrySetText(status, $"{assetId} {path}");
    }

    protected override void CreateGui(EditorGui gui)
    {
        this.gui = gui;
        gui.Load("assets/editor/Palette.html");
        gui.OnAction("palette-apply", action =>
        {
            if (action.EventType == "click" && gui.Presentation.TryFindElement("palette-status", out var status))
                gui.Presentation.TrySetText(status, "applied");
        });
        gui.OnAction("palette-new", action =>
        {
            if (action.EventType == "click")
                EditorWindows.OpenNew<PaletteWindow>();
        });
    }
}
