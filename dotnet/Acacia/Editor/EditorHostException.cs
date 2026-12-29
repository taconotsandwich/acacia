namespace Acacia.Editor;

/// <summary>Thrown when the editor host rejects a request with an <see cref="EditorHostErrorKind"/>.</summary>
public sealed class EditorHostException : InvalidOperationException
{
    public EditorHostException(EditorHostErrorKind kind, string message)
        : base(message)
    {
        Kind = kind;
    }

    public EditorHostException(EditorHostErrorKind kind, string message, Exception? innerException)
        : base(message, innerException)
    {
        Kind = kind;
    }

    public EditorHostErrorKind Kind { get; }
}
