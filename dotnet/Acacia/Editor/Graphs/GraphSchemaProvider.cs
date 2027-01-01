namespace Acacia.Editor.Graphs;

public abstract class GraphSchemaProvider
{
    protected GraphSchemaProvider() { }

    protected abstract GraphSchema Schema();

    protected virtual void Validate(GraphDocument graph, GraphDiagnostics diagnostics) { }

    protected virtual ConnectionDecision ConnectionPolicy(
        GraphDocument graph,
        ConnectionEnd output,
        ConnectionEnd input
    )
    {
        if (output.Node.Id == input.Node.Id)
        {
            return new ConnectionDecision.Rejected("graph.self_connection", "a node cannot connect to itself");
        }

        if (string.Equals(output.Port.DataType, input.Port.DataType, StringComparison.Ordinal))
        {
            return new ConnectionDecision.Allowed();
        }

        return new ConnectionDecision.Rejected(
            "graph.port_type",
            $"port types '{output.Port.DataType}' and '{input.Port.DataType}' are not compatible"
        );
    }

    protected virtual IReadOnlyList<GraphChoice> PropertyChoices(
        string source,
        string? filter,
        IReadOnlyList<string> files
    ) => throw new NotSupportedException($"this domain offers no choices from '{source}'");

    protected virtual GraphSubgraphDescriptor? SubgraphDescriptor(GraphDocument subgraph) => null;

    protected virtual IReadOnlyList<GraphContextAction> ContextActions(
        GraphDocument graph,
        GraphContextTarget target
    ) => Array.Empty<GraphContextAction>();

    protected virtual GraphActionOutcome ExecuteContextAction(
        GraphDocument graph,
        string actionId,
        GraphContextTarget target
    ) => throw new InvalidOperationException($"graph context action '{actionId}' is unknown");

    protected virtual IReadOnlyList<NodeKindDescriptor> SearchEntries(GraphDocument graph, string query) =>
        Array.Empty<NodeKindDescriptor>();

    internal GraphSchema CallSchema() => Schema();

    internal void CallValidate(GraphDocument graph, GraphDiagnostics diagnostics) => Validate(graph, diagnostics);

    internal ConnectionDecision CallConnectionPolicy(GraphDocument graph, ConnectionEnd output, ConnectionEnd input) =>
        ConnectionPolicy(graph, output, input);

    internal IReadOnlyList<GraphChoice> CallPropertyChoices(
        string source,
        string? filter,
        IReadOnlyList<string> files
    ) => PropertyChoices(source, filter, files);

    internal GraphSubgraphDescriptor? CallSubgraphDescriptor(GraphDocument subgraph) => SubgraphDescriptor(subgraph);

    internal IReadOnlyList<GraphContextAction> CallContextActions(GraphDocument graph, GraphContextTarget target) =>
        ContextActions(graph, target);

    internal GraphActionOutcome CallExecuteContextAction(
        GraphDocument graph,
        string actionId,
        GraphContextTarget target
    ) => ExecuteContextAction(graph, actionId, target);

    internal IReadOnlyList<NodeKindDescriptor> CallSearchEntries(GraphDocument graph, string query) =>
        SearchEntries(graph, query);
}
