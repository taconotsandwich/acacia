using System.Numerics;
using System.Text.Json;
using Acacia.Editor.Graphs;
using Acacia.Engine;
using Xunit;
using NodeId = Acacia.Editor.Graphs.NodeId;

namespace Acacia.Editor.Tests;

public sealed class GraphPluginHostTests
{
    [Fact]
    public void SourceGeneratorDiscoversGraphProvidersAndStartupSessionDispatchesAllOperations()
    {
        var testAssemblyPath = typeof(GraphPluginHostTests).Assembly.Location;
        using var session = EditorPluginBootstrap.CreateStartupSessionForTesting(
            [testAssemblyPath],
            enginePackages: ["acacia-ui"]
        );

        Assert.Contains(session.Declarations.GraphSchemas, entry => entry.Domain == "acacia.test.graph");
        Assert.Contains(session.Declarations.GraphLiveAdapters, entry => entry.Domain == "acacia.test.graph");
        Assert.Contains(session.Declarations.GraphNodePreviewProviders, entry => entry.Domain == "acacia.test.graph");

        var nodeId = NodeId.New();
        var outPort = PortId.New();
        var inPort = PortId.New();
        var doc = new GraphDocument(GraphId.New(), "acacia.test.graph", 0)
        {
            Nodes =
            [
                new GraphNode
                {
                    Id = nodeId,
                    Kind = "acacia.test.node",
                    Ports =
                    [
                        new GraphPort
                        {
                            Id = outPort,
                            Definition = "out",
                            Direction = PortDirection.Output,
                            DataType = "acacia.test.float",
                            Capacity = PortCapacity.Multi,
                        },
                        new GraphPort
                        {
                            Id = inPort,
                            Definition = "in",
                            Direction = PortDirection.Input,
                            DataType = "acacia.test.float",
                            Capacity = PortCapacity.Single,
                        },
                    ],
                },
            ],
        };

        var schemas = CallOk(session, "graphSchemas", "null");
        Assert.Equal("acacia.test.graph", schemas.GetProperty("schemas")[0].GetProperty("domain").GetString());
        Assert.Empty(schemas.GetProperty("failures").EnumerateArray());

        var emptyDoc = new GraphDocument(GraphId.New(), "acacia.test.graph", 0);
        var validate = CallOk(
            session,
            "graphValidate",
            $$"""{"domain":"acacia.test.graph","graph":{{GraphJson.Serialize(emptyDoc)}}}"""
        );
        Assert.Equal("test.empty", validate[0].GetProperty("code").GetString());

        var connections = CallOk(
            session,
            "graphConnections",
            $$"""
            {
              "domain": "acacia.test.graph",
              "graph": {{GraphJson.Serialize(doc)}},
              "proposals": [{ "output": "{{outPort}}", "input": "{{inPort}}" }]
            }
            """
        );
        var decision = GraphJson.Deserialize<ConnectionDecision>(connections[0]);
        Assert.IsType<ConnectionDecision.Rejected>(decision);

        var choices = CallOk(
            session,
            "graphPropertyChoices",
            """{"domain":"acacia.test.graph","source":"modes","filter":"fast","files":["a.graph"]}"""
        );
        Assert.Equal("fast", choices[0].GetProperty("value").GetString());

        var subgraph = CallOk(
            session,
            "graphSubgraphDescriptor",
            $$"""{"domain":"acacia.test.graph","graph":{{GraphJson.Serialize(doc)}}}"""
        );
        Assert.Equal("Test Subgraph", subgraph.GetProperty("title").GetString());

        var target = new GraphContextTarget.Canvas(new Vector2(5f, 6f));
        var actions = CallOk(
            session,
            "graphContextActions",
            $$"""
            {
              "domain": "acacia.test.graph",
              "graph": {{GraphJson.Serialize(doc)}},
              "target": {{GraphJson.Serialize(target)}}
            }
            """
        );
        Assert.Equal("test.action.ping", actions[0].GetProperty("id").GetString());

        var outcome = CallOk(
            session,
            "graphExecuteContextAction",
            $$"""
            {
              "domain": "acacia.test.graph",
              "graph": {{GraphJson.Serialize(doc)}},
              "action": "test.action.ping",
              "target": {{GraphJson.Serialize(target)}}
            }
            """
        );
        Assert.Equal("pong", outcome.GetProperty("message").GetString());

        var search = CallOk(
            session,
            "graphSearchEntries",
            $$"""{"domain":"acacia.test.graph","graph":{{GraphJson.Serialize(doc)}},"query":"dyn"}"""
        );
        Assert.Equal("acacia.test.dynamic", search[0].GetProperty("reference").GetString());

        var liveAdapters = CallOk(session, "graphLiveAdapters", "null");
        Assert.Equal(
            "acacia.test.live",
            liveAdapters.GetProperty("adapters")[0].GetProperty("inspectionDomain").GetString()
        );

        var snapshot = new GraphLiveSnapshot
        {
            Session = Guid.NewGuid(),
            Domain = "acacia.test.live",
            Frame = 9,
            Records =
            [
                new GraphLiveRecord
                {
                    Entity = Guid.NewGuid(),
                    GraphRevision = new GraphLiveRevision { Graph = doc.Id.Value, Revision = 0 },
                    Payload = [1, 2, 3],
                },
            ],
        };
        var liveReading = CallOk(
            session,
            "graphLiveMapSnapshot",
            $$"""
            {
              "domain": "acacia.test.graph",
              "assetId": "{{new AssetId(Guid.NewGuid())}}",
              "document": {{GraphJson.Serialize(doc)}},
              "snapshot": {{GraphJson.Serialize(snapshot)}}
            }
            """
        );
        var decodedReading = GraphJson.Deserialize<GraphLiveReading>(liveReading);
        Assert.Single(decodedReading.Targets);
        Assert.Equal("payload:3", decodedReading.Targets[0].Nodes[nodeId].Value);

        var previewProviders = CallOk(session, "graphNodePreviewProviders", "null");
        Assert.Equal(
            "acacia.test.graph",
            previewProviders.GetProperty("providers")[0].GetProperty("domain").GetString()
        );

        var previewRequest = new GraphNodePreviewRequest
        {
            Session = GraphSessionId.New(),
            AssetId = new AssetId(Guid.NewGuid()),
            Node = nodeId,
            NodeKind = "acacia.test.node",
        };
        var previewAnswer = CallOk(
            session,
            "graphNodePreview",
            $$"""{"domain":"acacia.test.graph","request":{{GraphJson.Serialize(previewRequest)}}}"""
        );
        var decodedPreview = GraphJson.Deserialize<GraphNodePreviewAnswer>(previewAnswer);
        var rgba = Assert.IsType<GraphNodePreviewPayload.Rgba8>(decodedPreview.Payload);
        Assert.Equal(new byte[] { 10, 20, 30, 255 }, rgba.Pixels);

        var failingRequest = new GraphNodePreviewRequest
        {
            Session = GraphSessionId.New(),
            AssetId = new AssetId(Guid.NewGuid()),
            Node = nodeId,
            NodeKind = "acacia.test.failing_preview",
        };
        var failingAnswer = CallOk(
            session,
            "graphNodePreview",
            $$"""{"domain":"acacia.test.graph","request":{{GraphJson.Serialize(failingRequest)}}}"""
        );
        var decodedFailed = GraphJson.Deserialize<GraphNodePreviewAnswer>(failingAnswer);
        var failed = Assert.IsType<GraphNodePreviewPayload.Failed>(decodedFailed.Payload);
        Assert.Equal("preview boom", failed.Message);
        var detail = failingAnswer.GetProperty("detail").GetString();
        Assert.NotNull(detail);
        Assert.Contains("InvalidOperationException", detail, StringComparison.Ordinal);
        Assert.Contains("preview boom", detail, StringComparison.Ordinal);
        Assert.Contains("ThrowPreviewFailure", detail, StringComparison.Ordinal);
    }

    private static JsonElement CallOk(
        EditorPluginBootstrap.EditorPluginStartupSession session,
        string operation,
        string argumentsJson
    )
    {
        var reply = session.CallGraph($"{{\"operation\":\"{operation}\",\"arguments\":{argumentsJson}}}");
        using var doc = JsonDocument.Parse(reply);
        Assert.True(
            doc.RootElement.TryGetProperty("ok", out var ok),
            $"Expected 'ok' envelope for {operation}, got: {reply}"
        );
        return ok.Clone();
    }
}
