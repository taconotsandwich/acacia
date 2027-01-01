namespace Acacia.Editor.Graphs;

public sealed record GraphEditOutcome
{
    public GraphTransactionId TransactionId { get; init; }

    public ulong Revision { get; init; }

    public IReadOnlyList<GraphElementId> Created { get; init; } = Array.Empty<GraphElementId>();

    public IReadOnlyList<GraphElementId> Affected { get; init; } = Array.Empty<GraphElementId>();

    public GraphImportState ImportState { get; init; } = new GraphImportState.NotAttempted();
}
