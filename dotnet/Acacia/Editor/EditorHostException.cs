namespace Acacia.Editor;

/// <summary>
/// Thrown when the editor cannot do what an editor script asked of it. Every editor exception derives
/// from this one.
/// </summary>
public class EditorHostException : InvalidOperationException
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
