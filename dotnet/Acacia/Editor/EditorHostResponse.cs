namespace Acacia.Editor;

internal sealed record EditorHostResponse(
    object? Value,
    EditorHostError? Error)
{
    public static EditorHostResponse Success(object? value = null) => new(value, Error: null);

    public static EditorHostResponse Failure(EditorHostErrorKind kind, string message) =>
        new(Value: null, new EditorHostError(kind, message));
}
