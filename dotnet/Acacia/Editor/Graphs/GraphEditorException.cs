namespace Acacia.Editor.Graphs;

public sealed class GraphEditorException : Exception
{
    internal GraphEditorException(GraphEditorError error, string message, Exception? innerException = null)
        : base(message, innerException)
    {
        Error = error;
    }

    public GraphEditorError Error { get; }
}
