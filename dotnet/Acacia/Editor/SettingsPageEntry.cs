using Acacia.Editor.Settings;

namespace Acacia.Editor;

internal sealed record SettingsPageEntry(SettingsPageDescriptor Descriptor, Func<SettingsPage> Create);
