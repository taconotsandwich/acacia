namespace Acacia.Editor;

internal sealed record EditorShortcutEntry(string CommandId, string Shortcut, Type? Context);
