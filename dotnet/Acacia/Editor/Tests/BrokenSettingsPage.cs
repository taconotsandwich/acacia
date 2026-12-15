using Acacia.Editor.Settings;

namespace Acacia.Editor.Tests;

[SettingsPage(Path)]
public sealed class BrokenSettingsPage : SettingsPage
{
    public const string Path = "Preferences/Acacia Tests Broken";

    protected override void CreateGUI(EditorGui gui)
    {
        DeclaredSettingsPage.Events.Add("broken:create");
        throw new InvalidOperationException("the page cannot build");
    }

    protected override void OnDeactivate() => DeclaredSettingsPage.Events.Add("broken:deactivate");
}
