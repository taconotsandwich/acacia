namespace Acacia.Editor;

internal sealed record EditorHostError(
    EditorHostErrorKind Kind,
    string Message);
