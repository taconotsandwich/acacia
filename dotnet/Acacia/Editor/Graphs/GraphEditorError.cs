namespace Acacia.Editor.Graphs;

public abstract record GraphEditorError
{
    private GraphEditorError() { }

    public sealed record EditorContext(string Detail) : GraphEditorError;

    public sealed record MissingField(string Field) : GraphEditorError;

    public sealed record UnexpectedValue(string Field) : GraphEditorError;

    public sealed record DecodeResponse(string Detail) : GraphEditorError;

    public sealed record EncodeRequest(string Detail) : GraphEditorError;

    public sealed record InvalidSessionId(string Value) : GraphEditorError;

    public sealed record InvalidAssetId(string Value) : GraphEditorError;

    public sealed record InvalidElementId(string Value) : GraphEditorError;
}
