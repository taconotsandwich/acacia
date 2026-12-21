namespace Acacia.Editor.Graphs;

public abstract record GraphActionError
{
    private GraphActionError() { }

    public sealed record UnknownAction(string Id) : GraphActionError;

    public sealed record InvalidTarget(string Reason) : GraphActionError;

    public sealed record Unsupported(string Reason) : GraphActionError;

    public sealed record Domain(string Message) : GraphActionError;
}
