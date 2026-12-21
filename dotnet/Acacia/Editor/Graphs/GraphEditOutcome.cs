namespace Acacia.Editor.Graphs;

public sealed record GraphEditOutcome
{
    public string TransactionId { get; init; } = string.Empty;

    public ulong Revision { get; init; }

    public IReadOnlyList<GraphElementId> Created { get; init; } = Array.Empty<GraphElementId>();

    public IReadOnlyList<GraphElementId> Affected { get; init; } = Array.Empty<GraphElementId>();

    public GraphImportState ImportState { get; init; } = new GraphImportState.NotAttempted();
}
