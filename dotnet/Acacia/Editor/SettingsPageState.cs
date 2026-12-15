using Acacia.Engine.UI;

namespace Acacia.Editor;

/// <summary>
/// The settings page Project Settings shows, as the editor host reads it: the
/// document its GUI presents, the repaints it asked for and which showing it is.
/// </summary>
internal sealed record SettingsPageState(string Path, string? Document, ulong Repaints, ulong Instance);
