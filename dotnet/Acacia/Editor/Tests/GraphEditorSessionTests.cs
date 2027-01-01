using System.Numerics;
using System.Text.Json;
using Acacia.Editor.Graphs;
using Acacia.Engine;
using Xunit;

namespace Acacia.Editor.Tests;

public sealed class GraphEditorSessionTests
{
    private sealed class RecordingTransport : IEditorHostTransport
    {
        public List<(string Api, JsonElement Arguments)> Calls { get; } = new();
        public Func<string, JsonElement, string> Handler { get; init; } = (_, _) => Ok("null");

        public string Dispatch(string requestJson)
        {
            using var doc = JsonDocument.Parse(requestJson);
            var api = doc.RootElement.GetProperty("api").GetString() ?? string.Empty;
            var args = doc.RootElement.GetProperty("arguments").Clone();
            Calls.Add((api, args));
            return Handler(api, args);
        }
    }

    private static string Ok(string valueJson) =>
        $"{{\"value\":{valueJson},\"error\":null,\"message\":\"\",\"refreshHints\":[]}}";

    [Fact]
    public void GraphEditorAndSessionHandleDispatchMultiSessionRoutesOverNativeWire()
    {
        var sessionA = GraphSessionId.New();
        var sessionB = GraphSessionId.New();
        var assetA = new AssetId(Guid.NewGuid());
        var assetB = new AssetId(Guid.NewGuid());
        var graphId = GraphId.New();
        var nodeId = GraphNodeId.New();
        var fromPort = GraphPortId.New();
        var toPort = GraphPortId.New();
        var edgeId = GraphEdgeId.New();
        var variableId = GraphVariableId.New();

        string SnapshotJson(GraphSessionId sid, AssetId aid) =>
            Ok(
                $$"""
                {
                  "sessionId": "{{sid}}",
                  "assetId": "{{aid}}",
                  "sourcePath": "assets/demo.graph",
                  "sourceHash": "abc123",
                  "revision": 4,
                  "document": {
                    "format_version": 0,
                    "id": "{{graphId}}",
                    "domain": "acacia.demo",
                    "domain_version": 0,
                    "settings": {},
                    "nodes": [],
                    "edges": [],
                    "variables": [],
                    "groups": [],
                    "notes": [],
                    "extensions": {}
                  },
                  "view": { "pan": [10.0, 20.0], "zoom": 1.25, "selection": [], "primary": null },
                  "diagnostics": [],
                  "importState": { "status": "Imported", "message": null },
                  "nodeCreateOptions": [{ "kind": "acacia.demo.add", "label": "Add", "category": "Math" }]
                }
                """
            );

        string EditOutcomeJson() =>
            Ok(
                $$"""
                {
                  "transactionId": "{{GraphTransactionId.New()}}",
                  "revision": 5,
                  "created": [{ "kind": "node", "id": "{{nodeId}}" }],
                  "affected": [{ "kind": "node", "id": "{{nodeId}}" }],
                  "importState": { "status": "Imported", "message": null }
                }
                """
            );

        var transport = new RecordingTransport
        {
            Handler = (api, _) =>
                api switch
                {
                    RouteIds.EDITOR_SESSION_GRAPH_OPEN => SnapshotJson(sessionA, assetA),
                    RouteIds.EDITOR_SESSION_GRAPH_OPEN_NEW => SnapshotJson(sessionB, assetB),
                    RouteIds.EDITOR_SESSION_GRAPH_CREATE_FROM_TEMPLATE => Ok(
                        $$$"""{"sessionId":"{{{sessionA}}}","assetId":"{{{assetA}}}"}"""
                    ),
                    RouteIds.EDITOR_SESSION_GRAPH_LIST_SESSIONS => Ok(
                        $$"""
                        {
                          "activeSessionId": "{{sessionB}}",
                          "sessions": [
                            {
                              "sessionId": "{{sessionA}}",
                              "assetId": "{{assetA}}",
                              "sourcePath": "assets/a.graph",
                              "domain": "acacia.demo",
                              "revision": 4,
                              "active": false
                            },
                            {
                              "sessionId": "{{sessionB}}",
                              "assetId": "{{assetB}}",
                              "sourcePath": "assets/b.graph",
                              "domain": "acacia.demo",
                              "revision": 7,
                              "active": true
                            }
                          ]
                        }
                        """
                    ),
                    RouteIds.EDITOR_SESSION_GRAPH_SET_ACTIVE_SESSION
                    or RouteIds.EDITOR_SESSION_GRAPH_EMBED_IN_WINDOW
                    or RouteIds.EDITOR_SESSION_GRAPH_RELOAD
                    or RouteIds.EDITOR_SESSION_GRAPH_SNAPSHOT
                    or RouteIds.EDITOR_SESSION_GRAPH_REVEAL_NODE => SnapshotJson(sessionB, assetB),
                    RouteIds.EDITOR_SESSION_GRAPH_SELECT
                    or RouteIds.EDITOR_SESSION_GRAPH_SET_VIEWPORT
                    or RouteIds.EDITOR_SESSION_GRAPH_FRAME_SELECTION => Ok(
                        $$"""
                        {
                          "pan": [1.0, 2.0],
                          "zoom": 1.5,
                          "selection": [{ "kind": "node", "id": "{{nodeId}}" }],
                          "primary": { "kind": "node", "id": "{{nodeId}}" }
                        }
                        """
                    ),
                    RouteIds.EDITOR_SESSION_GRAPH_CREATE_NODE
                    or RouteIds.EDITOR_SESSION_GRAPH_MOVE_NODE
                    or RouteIds.EDITOR_SESSION_GRAPH_DELETE_SELECTION
                    or RouteIds.EDITOR_SESSION_GRAPH_CONNECT_PORTS
                    or RouteIds.EDITOR_SESSION_GRAPH_DISCONNECT_EDGE
                    or RouteIds.EDITOR_SESSION_GRAPH_SET_NODE_PROPERTY
                    or RouteIds.EDITOR_SESSION_GRAPH_ADD_VARIABLE
                    or RouteIds.EDITOR_SESSION_GRAPH_RENAME_VARIABLE
                    or RouteIds.EDITOR_SESSION_GRAPH_SET_VARIABLE_DEFAULT
                    or RouteIds.EDITOR_SESSION_GRAPH_REMOVE_VARIABLE => EditOutcomeJson(),
                    RouteIds.EDITOR_SESSION_GRAPH_LIVE_STATE => Ok(
                        """
                        {
                          "active": true,
                          "frame": 12,
                          "targets": [],
                          "target": null,
                          "pinnedTarget": null,
                          "stale": false,
                          "runningRevision": 5,
                          "authoredRevision": 5,
                          "nodes": {},
                          "edges": {},
                          "diagnostic": null
                        }
                        """
                    ),
                    RouteIds.EDITOR_SESSION_GRAPH_CONTEXT_ACTIONS => Ok(
                        """[{"id":"demo.ping","label":"Ping","category":"Demo","shortcut":null,"enabled":true}]"""
                    ),
                    RouteIds.EDITOR_SESSION_GRAPH_EXECUTE_CONTEXT_ACTION => Ok(
                        $$"""
                        {
                          "edit": null,
                          "openAsset": "{{assetA}}",
                          "revealNode": { "graph": "{{graphId}}", "node": "{{nodeId}}" },
                          "message": "done"
                        }
                        """
                    ),
                    RouteIds.EDITOR_SESSION_GRAPH_SEARCH_ENTRIES => Ok(
                        """
                        [
                          {
                            "reference": "acacia.demo.dyn",
                            "version": 0,
                            "title": "Dynamic",
                            "category": "Demo",
                            "capabilities": "SELECTABLE",
                            "dynamic_ports": "none"
                          }
                        ]
                        """
                    ),
                    RouteIds.EDITOR_SESSION_GRAPH_NODE_PREVIEWS => Ok(
                        $$"""
                        [
                          {
                            "node": "{{nodeId}}",
                            "payload": { "kind": "rgba8", "width": 1, "height": 1, "pixels": [1, 2, 3, 255] }
                          }
                        ]
                        """
                    ),
                    RouteIds.EDITOR_SESSION_GRAPH_CLOSE or RouteIds.EDITOR_SESSION_GRAPH_SET_DEBUG_TARGET => Ok("null"),
                    _ => throw new InvalidOperationException($"Unexpected route {api}"),
                },
        };

        using var scope = EditorApi.InstallNativeHost(transport);

        var debugTarget = new NodeId(Guid.NewGuid());
        var opened = GraphEditor.Open(assetA);
        Assert.Equal(sessionA, opened.Id);
        Assert.Equal(assetA, opened.AssetId);

        var second = GraphEditor.OpenNew(assetB);
        Assert.Equal(sessionB, second.Id);

        var fromTemplate = GraphEditor.CreateFromTemplate("acacia.demo.empty", "MyGraph");
        Assert.Equal(sessionA, fromTemplate.Id);

        var sessions = GraphEditor.OpenSessions();
        Assert.Equal(2, sessions.Count);
        var active = GraphEditor.ActiveSession();
        Assert.Equal(sessionB, active!.Value.Id);

        var activated = GraphEditor.SetActiveSession(sessionB);
        Assert.Equal(sessionB, activated.SessionId);

        var embedded = GraphEditor.EmbedInWindow(sessionB, "demo.custom.window");
        Assert.Equal(sessionB, embedded.SessionId);

        Assert.Equal(4UL, second.Snapshot().Revision);
        Assert.Equal(4UL, second.Reload().Revision);
        Assert.Equal(1.5f, second.Select(new GraphElementId.Node(nodeId), false).Zoom);
        Assert.Equal(5UL, second.CreateNode("acacia.demo.add", new Vector2(4f, 8f)).Revision);
        Assert.Equal(5UL, second.MoveNode(nodeId, new Vector2(16f, 24f)).Revision);
        Assert.NotNull(second.DeleteSelection());
        Assert.Equal(5UL, second.Connect(fromPort, toPort).Revision);
        Assert.Equal(5UL, second.Disconnect(edgeId).Revision);
        Assert.Equal(5UL, second.SetNodePropertyText(nodeId, "name", "n1").Revision);
        Assert.Equal(1.5f, second.SetViewport(new Vector2(3f, 4f), 1.5f).Zoom);
        Assert.Equal(1.5f, second.FrameSelection().Zoom);
        Assert.Equal(sessionB, GraphSessionHandle.RevealNode(graphId, nodeId).SessionId);
        Assert.Equal(5UL, second.CreateVariable("acacia.demo.float", "x", "1.0").Revision);
        Assert.Equal(5UL, second.RenameVariable(variableId, "y").Revision);
        Assert.Equal(5UL, second.SetVariableDefaultText(variableId, "2.0", 0).Revision);
        Assert.Equal(5UL, second.DeleteVariable(variableId).Revision);
        Assert.Equal(12UL, second.LiveState().Frame);
        second.SetDebugTarget(debugTarget);
        Assert.Single(second.ContextActions(new GraphContextTarget.Canvas(new Vector2(1f, 2f))));
        var exec = second.ExecuteContextAction("demo.ping", new GraphContextTarget.Node(nodeId));
        Assert.Equal("done", exec.Message);
        Assert.Equal(assetA, exec.OpenAsset);
        Assert.Equal((graphId, nodeId), exec.RevealNode);
        Assert.Single(second.SearchEntries("dyn"));
        var previews = second.NodePreviews([nodeId]);
        var rgba = Assert.IsType<GraphNodePreviewPayload.Rgba8>(Assert.Single(previews).Payload);
        Assert.Equal(new byte[] { 1, 2, 3, 255 }, rgba.Pixels);
        second.Close();

        var pinCall = transport.Calls.Single(call => call.Api == RouteIds.EDITOR_SESSION_GRAPH_SET_DEBUG_TARGET);
        Assert.Equal(debugTarget.ToString(), pinCall.Arguments.GetProperty("entity").GetString());

        var embedCall = transport.Calls.Single(call => call.Api == RouteIds.EDITOR_SESSION_GRAPH_EMBED_IN_WINDOW);
        Assert.Equal(sessionB.ToString(), embedCall.Arguments.GetProperty("session").GetString());
        Assert.Equal("demo.custom.window", embedCall.Arguments.GetProperty("window").GetString());
    }

    [Theory]
    [InlineData("State", EditorHostErrorKind.State)]
    [InlineData("Validation", EditorHostErrorKind.Validation)]
    public void ARefusedGraphCallIsAnEditorHostExceptionWithTheHostsReason(string kind, EditorHostErrorKind expected)
    {
        var transport = new RecordingTransport
        {
            Handler = (_, _) => $$"""
                {
                  "value": null,
                  "error": { "kind": "{{kind}}", "message": "No such graph." },
                  "message": "",
                  "refreshHints": []
                }
                """,
        };
        using var scope = EditorApi.InstallNativeHost(transport);

        var refused = Assert.IsAssignableFrom<EditorHostException>(
            Record.Exception(() => GraphEditor.Open(new AssetId(Guid.NewGuid())))
        );
        Assert.Equal(expected, refused.Kind);
        Assert.Contains("No such graph.", refused.Message);
        Assert.IsType<GraphEditorException>(refused);
    }

    [Fact]
    public void AReplyWithoutARequiredFieldKeepsItsOwnGraphError()
    {
        var transport = new RecordingTransport { Handler = (_, _) => Ok("{}") };
        using var scope = EditorApi.InstallNativeHost(transport);

        var error = Assert.Throws<GraphEditorException>(() => GraphEditor.Open(new AssetId(Guid.NewGuid())));
        Assert.IsType<GraphEditorError.MissingField>(error.Error);
        Assert.Equal(EditorHostErrorKind.HostFailure, error.Kind);
    }
}
