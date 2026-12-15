namespace Acacia.Editor.Settings;

public sealed record SettingsPageDescriptor(
    string Path,
    SettingsScope Scope,
    IReadOnlyList<string> Keywords);
