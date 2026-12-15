namespace Acacia.Editor;

internal sealed record EditorWindowStateLocation(string ProjectIdentity, string File, bool IgnoreSavedState = false);
