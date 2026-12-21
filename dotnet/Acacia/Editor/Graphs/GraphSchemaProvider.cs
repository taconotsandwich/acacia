namespace Acacia.Editor.Graphs;

public abstract class GraphSchemaProvider
{
    protected GraphSchemaProvider() { }

    public abstract GraphSchema Schema();

    public virtual void Validate(GraphDocument graph, GraphDiagnostics diagnostics) { }

    public virtual ConnectionDecision ConnectionPolicy(GraphDocument graph, ConnectionEnd output, ConnectionEnd input)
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

    public virtual IReadOnlyList<GraphChoice> PropertyChoices(
        string source,
        string? filter,
        IReadOnlyList<string> files
    ) => throw new NotSupportedException($"this domain offers no choices from '{source}'");

    public virtual GraphSubgraphDescriptor? SubgraphDescriptor(GraphDocument subgraph) => null;

    public virtual IReadOnlyList<GraphContextAction> ContextActions(GraphDocument graph, GraphContextTarget target) =>
        Array.Empty<GraphContextAction>();

    public virtual GraphActionOutcome ExecuteContextAction(
        GraphDocument graph,
        string actionId,
        GraphContextTarget target
    ) => throw new InvalidOperationException($"graph context action '{actionId}' is unknown");

    public virtual IReadOnlyList<NodeKindDescriptor> SearchEntries(GraphDocument graph, string query) =>
        Array.Empty<NodeKindDescriptor>();
}
