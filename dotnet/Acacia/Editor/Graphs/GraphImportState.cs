namespace Acacia.Editor.Graphs;

public abstract record GraphImportState
{
    private GraphImportState() { }

    public sealed record NotAttempted : GraphImportState;

    public sealed record Imported : GraphImportState;

    public sealed record Failed(string Message) : GraphImportState;
}
