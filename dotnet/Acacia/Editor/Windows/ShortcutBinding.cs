namespace Acacia.Editor.Windows;

/// <summary>
/// A chord, as in <c>Ctrl+Shift+B</c>, that runs a command. With a
/// <paramref name="Context"/> window id it runs only while that window has
/// focus.
/// </summary>
public sealed record ShortcutBinding(
    string CommandId,
    string Shortcut,
    string? Context = null);
