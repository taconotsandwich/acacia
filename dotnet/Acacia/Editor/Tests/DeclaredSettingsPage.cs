using System.Text.Json;
using Acacia.Editor.Assets;
using Acacia.Editor.Build;
using Acacia.Editor.Settings;
using Acacia.Editor.Windows;
using Acacia.Engine;
using Xunit;

namespace Acacia.Editor.Tests;

[SettingsPage(Path, Scope = SettingsScope.User, Keywords = new[] { "acme", "grid" })]
public sealed class DeclaredSettingsPage : SettingsPage
{
    public const string Path = "Preferences/Acacia Tests";
    public const string Document = "assets/editor/DeclaredSettingsPage.html";

    public DeclaredSettingsPage() => Events.Add("new");

    public static List<string> Events { get; } = new();

    protected override void CreateGUI(EditorGui gui)
    {
        Events.Add("create");
        gui.Load(Document);
    }

    protected override void OnDeactivate() => Events.Add("deactivate");
}
