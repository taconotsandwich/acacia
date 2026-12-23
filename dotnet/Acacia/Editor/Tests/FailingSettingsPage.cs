using Acacia.Editor.Settings;

namespace Acacia.Editor.Tests;

[SettingsPage(Path)]
public sealed class FailingSettingsPage : SettingsPage
{
    public const string Path = "Preferences/Acacia Tests Failing";
    public const string Failure = "the page cannot deactivate";

    protected override void OnDeactivate() => throw new InvalidOperationException(Failure);
}
