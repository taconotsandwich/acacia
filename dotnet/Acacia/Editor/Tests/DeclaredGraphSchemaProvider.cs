using Acacia.Editor.Graphs;
using Acacia.Engine;

namespace Acacia.Editor.Tests;

[GraphSchema("acacia.test.graph")]
internal sealed class DeclaredGraphSchemaProvider : GraphSchemaProvider
{
    public override GraphSchema Schema() =>
        new()
        {
            Domain = "acacia.test.graph",
            Version = 0,
            Capabilities = GraphCapabilities.Variables | GraphCapabilities.SubgraphInterface,
            Types = [new GraphTypeDescriptor { Reference = "acacia.test.float", DisplayName = "Float" }],
            Edges = [new EdgeKindDescriptor { Reference = "acacia.test.data", DisplayName = "Data" }],
            Nodes =
            [
                new NodeKindDescriptor
                {
                    Reference = "acacia.test.node",
                    Version = 0,
                    Title = "Test Node",
                    Category = "Test",
                    Capabilities = NodeCapabilities.Selectable | NodeCapabilities.Movable,
                },
            ],
            NodePreviews =
            [
                new GraphNodePreviewSpec { NodeKind = "acacia.test.node", Mode = GraphNodePreviewMode.Texture2D },
            ],
        };

    public override void Validate(GraphDocument graph, GraphDiagnostics diagnostics)
    {
        if (graph.Nodes.Count == 0)
        {
            diagnostics.Push(GraphDiagnostic.Warning("test.empty", "Graph has no nodes."));
        }
    }

    public override IReadOnlyList<GraphChoice> PropertyChoices(
        string source,
        string? filter,
        IReadOnlyList<string> files
    ) =>
        source == "modes"
            ? [new GraphChoice { Value = filter ?? "default", Label = $"Choice ({files.Count})" }]
            : base.PropertyChoices(source, filter, files);

    public override GraphSubgraphDescriptor? SubgraphDescriptor(GraphDocument subgraph) =>
        new()
        {
            AssetId = new AssetId(subgraph.Id.Value),
            Title = "Test Subgraph",
            Category = "Test",
            Ports =
            [
                new GraphSubgraphPort
                {
                    Direction = PortDirection.Output,
                    Name = "out",
                    DataType = "acacia.test.float",
                },
            ],
        };

    public override IReadOnlyList<GraphContextAction> ContextActions(GraphDocument graph, GraphContextTarget target) =>
        [
            new GraphContextAction
            {
                Id = "test.action.ping",
                Label = "Ping",
                Category = "Test",
                Enabled = true,
            },
        ];

    public override GraphActionOutcome ExecuteContextAction(
        GraphDocument graph,
        string actionId,
        GraphContextTarget target
    ) =>
        actionId == "test.action.ping"
            ? new GraphActionOutcome().WithMessage("pong")
            : base.ExecuteContextAction(graph, actionId, target);

    public override IReadOnlyList<NodeKindDescriptor> SearchEntries(GraphDocument graph, string query) =>
        query.Contains("dyn", StringComparison.OrdinalIgnoreCase)
            ?
            [
                new NodeKindDescriptor
                {
                    Reference = "acacia.test.dynamic",
                    Version = 0,
                    Title = "Dynamic Node",
                    Category = "Test",
                    Capabilities = NodeCapabilities.Selectable,
                },
            ]
            : Array.Empty<NodeKindDescriptor>();
}
