using System.Numerics;
using System.Text.Json;
using Acacia.Editor.Graphs;
using Acacia.Engine;
using Acacia.Engine.Mathematics;
using Xunit;

namespace Acacia.Editor.Tests;

public sealed class GraphModelJsonTests
{
    [Fact]
    public void GraphSchemaBitflagsAndEnumsRoundTripWithRustWireFormat()
    {
        var schema = new GraphSchema
        {
            Domain = "acacia.demo",
            Version = 0,
            Capabilities = GraphCapabilities.Variables | GraphCapabilities.SubgraphInterface,
            Types =
            [
                new GraphTypeDescriptor
                {
                    Reference = "acacia.demo.float",
                    DisplayName = "Float",
                    Color = new Color(0.25f, 0.5f, 0.75f, 1.0f),
                },
            ],
            Edges =
            [
                new EdgeKindDescriptor
                {
                    Reference = "acacia.demo.data",
                    DisplayName = "Data",
                    PortTypes = ["acacia.demo.float"],
                },
            ],
            Nodes =
            [
                new NodeKindDescriptor
                {
                    Reference = "acacia.demo.add",
                    Version = 0,
                    Title = "Add",
                    Category = "Math",
                    Capabilities = NodeCapabilities.Selectable | NodeCapabilities.Movable,
                    DynamicPorts = DynamicPortPolicy.InputsAndOutputs,
                    Ports =
                    [
                        new PortDescriptor
                        {
                            Reference = "in",
                            DisplayName = "In",
                            Direction = PortDirection.Input,
                            DataType = "acacia.demo.float",
                            Capacity = PortCapacity.Single,
                            Order = 0,
                            Orientation = PortOrientation.Horizontal,
                            DefaultValue = new GraphValue.Double(2.5),
                            Flags = PortFlags.Dynamic | PortFlags.Optional,
                        },
                    ],
                },
            ],
            NodePreviews =
            [
                new GraphNodePreviewSpec { NodeKind = "acacia.demo.add", Mode = GraphNodePreviewMode.Texture2D },
            ],
        };
        Assert.Null(typeof(GraphSchema).GetMethod("Validate"));

        var json = GraphJson.Serialize(schema);
        Assert.Contains("\"VARIABLES | SUBGRAPH_INTERFACE\"", json, StringComparison.Ordinal);
        Assert.Contains("\"SELECTABLE | MOVABLE\"", json, StringComparison.Ordinal);
        Assert.Contains("\"DYNAMIC | OPTIONAL\"", json, StringComparison.Ordinal);
        Assert.Contains("\"inputs_and_outputs\"", json, StringComparison.Ordinal);
        Assert.Contains("\"texture2_d\"", json, StringComparison.Ordinal);

        var decoded = GraphJson.Deserialize<GraphSchema>(json);
        Assert.Equal(schema.Domain, decoded.Domain);
        Assert.Equal(schema.Capabilities, decoded.Capabilities);
        Assert.Equal(GraphNodePreviewMode.Texture2D, decoded.NodePreviewMode("acacia.demo.add"));
        Assert.Equal(DynamicPortPolicy.InputsAndOutputs, decoded.NodeKind("acacia.demo.add")!.DynamicPorts);
        Assert.Equal(PortFlags.Dynamic | PortFlags.Optional, decoded.NodeKind("acacia.demo.add")!.Ports[0].Flags);
    }

    [Fact]
    public void GraphValuesCommandsPreviewsAndLiveStateRoundTripCleanly()
    {
        var nodeId = GraphNodeId.New();
        var portId = GraphPortId.New();
        var edgeId = GraphEdgeId.New();
        var graphId = GraphId.New();
        var assetId = new AssetId(Guid.NewGuid());

        GraphValue[] values =
        [
            new GraphValue.Bool(true),
            new GraphValue.Int64(-42),
            new GraphValue.UInt64(99),
            new GraphValue.Double(3.5),
            new GraphValue.String("hello"),
            new GraphValue.Enum("blend.add"),
            new GraphValue.Flags(["a", "b"]),
            new GraphValue.Vector2(1.0, 2.0),
            new GraphValue.Vector3(1.0, 2.0, 3.0),
            new GraphValue.Vector4(1.0, 2.0, 3.0, 4.0),
            new GraphValue.Color(0.1, 0.2, 0.3, 1.0),
            new GraphValue.Rect(0.0, 1.0, 10.0, 20.0),
            new GraphValue.Asset(new GraphAssetValue { Asset = assetId, Expected = "Texture" }),
            new GraphValue.Graph(graphId),
            new GraphValue.Node(nodeId),
            new GraphValue.Variable(GraphVariableId.New()),
            new GraphValue.List(new GraphListValue { ElementType = "float", Values = [new GraphValue.Double(1.0)] }),
            new GraphValue.Map(
                new GraphMapValue
                {
                    ValueType = "float",
                    Values = new Dictionary<string, GraphValue> { ["k"] = new GraphValue.Double(2.0) },
                }
            ),
        ];

        foreach (var value in values)
        {
            Assert.True(value.IsFinite);
            var roundTripped = GraphJson.Deserialize<GraphValue>(GraphJson.Serialize(value));
            Assert.Equal(value.GetType(), roundTripped.GetType());
        }

        Assert.True(new GraphValue.Node(GraphNodeId.Empty).IsReference);
        Assert.True(new GraphValue.Node(GraphNodeId.Empty).IsEmptyReference);
        Assert.False(new GraphValue.Double(double.NaN).IsFinite);

        var preview = new GraphNodePreviewAnswer
        {
            Node = nodeId,
            Payload = new GraphNodePreviewPayload.Rgba8(1, 1, [12, 34, 56, 255]),
        };
        var previewJson = GraphJson.Serialize(preview);
        Assert.Contains("[12,34,56,255]", previewJson, StringComparison.Ordinal);
        var decodedPreview = GraphJson.Deserialize<GraphNodePreviewAnswer>(previewJson);
        var rgba = Assert.IsType<GraphNodePreviewPayload.Rgba8>(decodedPreview.Payload);
        Assert.Equal(new byte[] { 12, 34, 56, 255 }, rgba.Pixels);

        var failedPreview = new GraphNodePreviewAnswer
        {
            Node = nodeId,
            Payload = new GraphNodePreviewPayload.Failed("shader compilation failed"),
        };
        var failedPreviewJson = GraphJson.Serialize(failedPreview);
        using (var failedDoc = JsonDocument.Parse(failedPreviewJson))
        {
            var payload = failedDoc.RootElement.GetProperty("payload");
            Assert.Equal("failed", payload.GetProperty("kind").GetString());
            Assert.Equal("shader compilation failed", payload.GetProperty("message").GetString());
        }

        var decodedFailed = GraphJson.Deserialize<GraphNodePreviewAnswer>(failedPreviewJson);
        var failed = Assert.IsType<GraphNodePreviewPayload.Failed>(decodedFailed.Payload);
        Assert.Equal("shader compilation failed", failed.Message);

        var command = new GraphCommand.SetNodeProperty(nodeId, "label", new GraphValue.String("updated"));
        var cmdJson = GraphJson.Serialize<GraphCommand>(command);
        Assert.Contains("\"SetNodeProperty\"", cmdJson, StringComparison.Ordinal);
        var decodedCmd = Assert.IsType<GraphCommand.SetNodeProperty>(GraphJson.Deserialize<GraphCommand>(cmdJson));
        Assert.Equal(nodeId, decodedCmd.Node);
        Assert.Equal("label", decodedCmd.Property);
        Assert.Equal(new GraphValue.String("updated"), decodedCmd.Value);

        var diagnostic = GraphDiagnostic
            .Error("test.code", "Missing input")
            .WithElement(new GraphElementId.Port(portId))
            .WithProperty("acacia.demo.prop");
        var diagJson = GraphJson.Serialize(diagnostic);
        using (var doc = JsonDocument.Parse(diagJson))
        {
            var propObj = doc.RootElement.GetProperty("property");
            Assert.Equal("acacia.demo.prop", propObj.GetProperty("key").GetString());
            Assert.True(Guid.TryParse(propObj.GetProperty("id").GetString(), out _));
        }

        var decodedDiag = GraphJson.Deserialize<GraphDiagnostic>(diagJson);
        Assert.Equal("acacia.demo.prop", decodedDiag.Property);
        Assert.Equal(new GraphElementId.Port(portId), decodedDiag.Element);

        var camelLiveJson = $$"""
            {
              "active": true,
              "frame": 7,
              "targets": [],
              "target": null,
              "pinnedTarget": "{{Guid.Empty:D}}",
              "stale": true,
              "runningRevision": 2,
              "authoredRevision": 3,
              "nodes": {
                "{{nodeId}}": {
                  "status": "active",
                  "progress": 0.5,
                  "value": "ok",
                  "diagnostic": null
                }
              },
              "edges": {
                "{{edgeId}}": { "active": true, "progress": 0.25 }
              },
              "diagnostic": null
            }
            """;
        var live = GraphJson.Deserialize<GraphLiveState>(camelLiveJson);
        Assert.True(live.Active);
        Assert.Equal(7UL, live.Frame);
        Assert.Equal(NodeId.Empty, live.PinnedTarget);
        Assert.Equal(2UL, live.RunningRevision);
        Assert.Equal(3UL, live.AuthoredRevision);
        Assert.Equal(GraphLiveStatus.Active, live.Nodes[nodeId].Status);
        Assert.True(live.Edges[edgeId].Active);
    }

    [Fact]
    public void GraphFragmentRoundTripsThroughSelectionAndToml()
    {
        var node = new GraphNode
        {
            Id = GraphNodeId.New(),
            Kind = "acacia.demo.add",
            KindVersion = 0,
            Position = new Vector2(12f, 34f),
            Properties = new Dictionary<string, GraphValue> { ["gain"] = new GraphValue.Double(1.5) },
        };
        var doc = new GraphDocument(GraphId.New(), "acacia.demo", 0) { Nodes = [node] };
        var fragment = GraphFragment.FromSelection(doc, [new GraphElementId.Node(node.Id)]);
        var toml = fragment.ToToml();
        var parsed = GraphFragment.FromToml(toml);
        Assert.Equal(0, parsed.FormatVersion);
        Assert.Equal("acacia.demo", parsed.Domain);
        Assert.Single(parsed.Nodes);
        Assert.Equal(node.Id, parsed.Nodes[0].Id);
        Assert.Equal(new GraphValue.Double(1.5), parsed.Nodes[0].Properties["gain"]);
    }
}
