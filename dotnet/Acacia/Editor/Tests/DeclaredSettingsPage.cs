using Acacia.Editor.Settings;

namespace Acacia.Editor.Tests;

[SettingsPage(Path, Scope = SettingsScope.User, Keywords = new[] { "acme", "grid" })]
public sealed class DeclaredSettingsPage : SettingsPage
{
    public const string Path = "Preferences/Acacia Tests";
    public const string Document = "assets/editor/DeclaredSettingsPage.html";

    public DeclaredSettingsPage() => Events.Add("new");

    public static List<string> Events { get; } = new();

    protected override void CreateGui(EditorGui gui)
    {
        Events.Add("create");
        gui.Load(Document);
    }

    protected override void OnDeactivate() => Events.Add("deactivate");
}
