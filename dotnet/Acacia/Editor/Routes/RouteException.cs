namespace Acacia.Editor.Routes;

/// <summary>
/// Thrown by a route method to answer its caller with an error <paramref name="code"/> of its own.
/// Any other exception answers <c>tool_failed</c>.
/// </summary>
public sealed class RouteException(string code, string message)
    : EditorHostException(EditorHostErrorKind.State, message)
{
    /// <summary>The error code the caller reads.</summary>
    public string Code { get; } = code;
}
