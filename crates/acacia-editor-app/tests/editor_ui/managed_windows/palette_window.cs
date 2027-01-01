using Acacia.Editor;
using Acacia.Editor.Windows;
using Acacia.Engine;
using Acacia.Engine.UI;

[EditorWindow("fixture.palette", DisplayName = "Palette", Category = "Tools", Dock = DockArea.Right, Instances = EditorWindowInstances.Multiple, Opens = new[] { "PaletteSwatch|acaciadata|0" })]
public sealed class PaletteWindow : EditorWindow
{
    private EditorGui? gui;

    protected override void OnFocus() => gui!.RequestRepaint();

    protected override void OnAssetOpened(AssetId asset, string path)
    {
        gui!.Load(path.Replace(".acaciadata", ".html"));
        gui.RequestRepaint();
        if (!gui.IsMounted)
            return;
        if (gui.Document.GetElementById("swatch-status") is { } status)
            Report(status, $"{asset} {path}");
    }

    protected override void CreateGui(EditorGui gui)
    {
        this.gui = gui;
        gui.Load("assets/editor/Palette.html");
        gui.OnAction("palette-apply", action =>
        {
            if (action.EventType == "click" && gui.Document.GetElementById("palette-status") is { } status)
                status.SetTextContent("applied");
        });
        gui.OnAction("palette-new", action =>
        {
            if (action.EventType == "click")
                EditorWindows.OpenNew<PaletteWindow>();
        });
    }

    // Shows the text only where each write told a change from a repeat.
    private static void Report(EditorElement status, string text)
    {
        var told = status.SetAttribute("title", text) && !status.SetAttribute("title", text)
            && status.ClassList.Add("told") && !status.ClassList.Add("told")
            && status.ClassList.Set("told", false) && !status.ClassList.Remove("told")
            && status.Style.SetProperty("opacity", "0.5") && status.Style.RemoveProperty("opacity")
            && !status.Style.RemoveProperty("opacity")
            && status.SetHidden(true) && status.SetHidden(false) && !status.SetHidden(false);
        if (!told || !status.SetTextContent(text) || status.SetTextContent(text))
            status.SetTextContent("a write misreported its change");
    }
}
