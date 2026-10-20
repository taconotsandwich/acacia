using Acacia.Editor;
using Acacia.Editor.Settings;
using Acacia.Engine;
using Acacia.Engine.UI;

public static class PageLog
{
    internal static void Write(string line) => System.IO.File.AppendAllText(MARKER, line + "\n");

    [OnCodeUnloading]
    private static void Unloading() => Write("unloading");
}

/// The Acme page shows the grid size it reads when built, and its Apply
/// button sets the size through the grid settings section.
[SettingsPage("Project/Acme", Keywords = new[] { "anvil" })]
public sealed class AcmePage : SettingsPage
{
    protected override void CreateGUI(EditorGui gui)
    {
        PageLog.Write("acme:create " + GetValue("grid/size"));
        gui.Load("assets/editor/Acme.html");
        gui.OnAction("acme-apply", action =>
        {
            if (action.Kind != UiActionKind.Click)
                return;
            SetValue("grid/size", "32");
            if (gui.Presentation.TryFindElement("acme-size", out var size))
                gui.Presentation.TrySetText(size, GetValue("grid/size"));
        });
    }

    protected override void OnDeactivate() => PageLog.Write("acme:deactivate");
}

[SettingsPage("Preferences/Other", Scope = SettingsScope.User)]
public sealed class OtherPage : SettingsPage
{
    protected override void CreateGUI(EditorGui gui) => PageLog.Write("other:create");

    protected override void OnDeactivate() => PageLog.Write("other:deactivate");
}
