namespace Acacia.Editor.Graphs;

/// <summary>Thrown when a graph session call fails.</summary>
public sealed class GraphEditorException : EditorHostException
{
    internal GraphEditorException(GraphEditorError error, string message, Exception? innerException = null)
        : base(KindOf(error, innerException), message, innerException)
    {
        Error = error;
    }

    public GraphEditorError Error { get; }

    private static EditorHostErrorKind KindOf(GraphEditorError error, Exception? cause) =>
        (error, cause) switch
        {
            (_, EditorHostException host) => host.Kind,
            (GraphEditorError.EncodeRequest, _) or (_, ArgumentException) => EditorHostErrorKind.InvalidArguments,
            _ => EditorHostErrorKind.HostFailure,
        };
}
