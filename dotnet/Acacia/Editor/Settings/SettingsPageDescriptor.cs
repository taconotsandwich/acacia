namespace Acacia.Editor.Settings;

internal sealed record SettingsPageDescriptor(string Path, SettingsScope Scope, IReadOnlyList<string> Keywords);
