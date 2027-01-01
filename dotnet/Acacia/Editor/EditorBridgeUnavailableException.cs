namespace Acacia.Editor;

/// <summary>Thrown when an editor-only API is called without the editor bridge installed.</summary>
public sealed class EditorBridgeUnavailableException : EditorHostException
{
    public EditorBridgeUnavailableException()
        : this("Acacia.Editor is a design-time API. The editor bridge has not been installed for this process.") { }

    public EditorBridgeUnavailableException(string message)
        : base(EditorHostErrorKind.MissingRoute, message) { }
}
