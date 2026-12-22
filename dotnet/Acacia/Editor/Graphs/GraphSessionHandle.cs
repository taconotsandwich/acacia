using System.Numerics;
using System.Text.Json;
using Acacia.Engine;

namespace Acacia.Editor.Graphs;

/// <summary>Handle addressing one open editor graph session across routes.</summary>
public readonly record struct GraphSessionHandle
{
    public GraphSessionHandle(GraphSessionId id, AssetId assetId)
    {
        Id = id;
        AssetId = assetId;
    }

    public GraphSessionId Id { get; }

    public AssetId AssetId { get; }

    public GraphEditorSnapshot Reload() =>
        GraphJson.DecodeSnapshot(
            GraphEditor.InvokeJson(RouteIds.EDITOR_SESSION_GRAPH_RELOAD, EditorApi.Arg("session", Id.ToString()))
        );

    public void Close() =>
        GraphEditor.InvokeVoid(RouteIds.EDITOR_SESSION_GRAPH_CLOSE, EditorApi.Arg("session", Id.ToString()));

    public GraphEditorSnapshot Snapshot() =>
        GraphJson.DecodeSnapshot(
            GraphEditor.InvokeJson(RouteIds.EDITOR_SESSION_GRAPH_SNAPSHOT, EditorApi.Arg("session", Id.ToString()))
        );

    public GraphViewState Select(GraphElementId? element, bool additive)
    {
        JsonElement reply;
        if (element is not null)
        {
            var (kind, id) = GraphJson.ElementKindAndId(element);
            reply = GraphEditor.InvokeJson(
                RouteIds.EDITOR_SESSION_GRAPH_SELECT,
                EditorApi.Arg("kind", kind),
                EditorApi.Arg("id", id),
                EditorApi.Arg("additive", additive),
                EditorApi.Arg("session", Id.ToString())
            );
        }
        else
        {
            reply = GraphEditor.InvokeJson(
                RouteIds.EDITOR_SESSION_GRAPH_SELECT,
                EditorApi.Arg("id", null),
                EditorApi.Arg("additive", additive),
                EditorApi.Arg("session", Id.ToString())
            );
        }

        return GraphJson.DecodeViewState(reply);
    }

    public GraphEditOutcome CreateNode(string kind, Vector2 position) =>
        GraphJson.DecodeEditOutcome(
            GraphEditor.InvokeJson(
                RouteIds.EDITOR_SESSION_GRAPH_CREATE_NODE,
                EditorApi.Arg("kind", kind),
                EditorApi.Arg("position", Vec2Wire(position)),
                EditorApi.Arg("session", Id.ToString())
            )
        );

    public GraphEditOutcome MoveNode(NodeId node, Vector2 position) =>
        GraphJson.DecodeEditOutcome(
            GraphEditor.InvokeJson(
                RouteIds.EDITOR_SESSION_GRAPH_MOVE_NODE,
                EditorApi.Arg("node", node.ToString()),
                EditorApi.Arg("position", Vec2Wire(position)),
                EditorApi.Arg("session", Id.ToString())
            )
        );

    public GraphEditOutcome? DeleteSelection()
    {
        var reply = GraphEditor.InvokeJson(
            RouteIds.EDITOR_SESSION_GRAPH_DELETE_SELECTION,
            EditorApi.Arg("session", Id.ToString())
        );
        return reply.ValueKind == JsonValueKind.Null ? null : GraphJson.DecodeEditOutcome(reply);
    }

    public GraphEditOutcome ConnectPorts(PortId from, PortId to) =>
        GraphJson.DecodeEditOutcome(
            GraphEditor.InvokeJson(
                RouteIds.EDITOR_SESSION_GRAPH_CONNECT_PORTS,
                EditorApi.Arg("from", from.ToString()),
                EditorApi.Arg("to", to.ToString()),
                EditorApi.Arg("session", Id.ToString())
            )
        );

    public GraphEditOutcome DisconnectEdge(EdgeId edge) =>
        GraphJson.DecodeEditOutcome(
            GraphEditor.InvokeJson(
                RouteIds.EDITOR_SESSION_GRAPH_DISCONNECT_EDGE,
                EditorApi.Arg("edge", edge.ToString()),
                EditorApi.Arg("session", Id.ToString())
            )
        );

    public GraphEditOutcome SetNodeProperty(NodeId node, string property, string value) =>
        GraphJson.DecodeEditOutcome(
            GraphEditor.InvokeJson(
                RouteIds.EDITOR_SESSION_GRAPH_SET_NODE_PROPERTY,
                EditorApi.Arg("node", node.ToString()),
                EditorApi.Arg("property", property),
                EditorApi.Arg("value", value),
                EditorApi.Arg("session", Id.ToString())
            )
        );

    public GraphViewState SetViewport(Vector2 pan, float zoom) =>
        GraphJson.DecodeViewState(
            GraphEditor.InvokeJson(
                RouteIds.EDITOR_SESSION_GRAPH_SET_VIEWPORT,
                EditorApi.Arg("pan", Vec2Wire(pan)),
                EditorApi.Arg("zoom", (double)zoom),
                EditorApi.Arg("session", Id.ToString())
            )
        );

    public GraphViewState FrameSelection() =>
        GraphJson.DecodeViewState(
            GraphEditor.InvokeJson(
                RouteIds.EDITOR_SESSION_GRAPH_FRAME_SELECTION,
                EditorApi.Arg("session", Id.ToString())
            )
        );

    public GraphEditorSnapshot RevealNode(GraphId graph, NodeId node) =>
        GraphJson.DecodeSnapshot(
            GraphEditor.InvokeJson(
                RouteIds.EDITOR_SESSION_GRAPH_REVEAL_NODE,
                EditorApi.Arg("graph", graph.ToString()),
                EditorApi.Arg("node", node.ToString())
            )
        );

    public GraphEditOutcome AddVariable(string dataType, string? name = null, string? defaultValue = null) =>
        GraphJson.DecodeEditOutcome(
            GraphEditor.InvokeJson(
                RouteIds.EDITOR_SESSION_GRAPH_ADD_VARIABLE,
                EditorApi.Arg("dataType", dataType),
                EditorApi.Arg("name", name),
                EditorApi.Arg("defaultValue", defaultValue),
                EditorApi.Arg("session", Id.ToString())
            )
        );

    public GraphEditOutcome RenameVariable(VariableId variable, string name) =>
        GraphJson.DecodeEditOutcome(
            GraphEditor.InvokeJson(
                RouteIds.EDITOR_SESSION_GRAPH_RENAME_VARIABLE,
                EditorApi.Arg("variable", variable.ToString()),
                EditorApi.Arg("name", name),
                EditorApi.Arg("session", Id.ToString())
            )
        );

    public GraphEditOutcome SetVariableDefault(VariableId variable, string? value = null, int? component = null) =>
        GraphJson.DecodeEditOutcome(
            GraphEditor.InvokeJson(
                RouteIds.EDITOR_SESSION_GRAPH_SET_VARIABLE_DEFAULT,
                EditorApi.Arg("variable", variable.ToString()),
                EditorApi.Arg("value", value),
                EditorApi.Arg("component", component is { } index ? (ulong)index : null),
                EditorApi.Arg("session", Id.ToString())
            )
        );

    public GraphEditOutcome RemoveVariable(VariableId variable) =>
        GraphJson.DecodeEditOutcome(
            GraphEditor.InvokeJson(
                RouteIds.EDITOR_SESSION_GRAPH_REMOVE_VARIABLE,
                EditorApi.Arg("variable", variable.ToString()),
                EditorApi.Arg("session", Id.ToString())
            )
        );

    public GraphLiveState LiveState()
    {
        var reply = GraphEditor.InvokeJson(
            RouteIds.EDITOR_SESSION_GRAPH_LIVE_STATE,
            EditorApi.Arg("session", Id.ToString())
        );
        return DecodeJson<GraphLiveState>(reply);
    }

    public void SetDebugTarget(string? entity) =>
        GraphEditor.InvokeVoid(
            RouteIds.EDITOR_SESSION_GRAPH_SET_DEBUG_TARGET,
            EditorApi.Arg("entity", entity),
            EditorApi.Arg("session", Id.ToString())
        );

    public IReadOnlyList<GraphContextAction> ContextActions(GraphContextTarget target)
    {
        var reply = GraphEditor.InvokeJson(
            RouteIds.EDITOR_SESSION_GRAPH_CONTEXT_ACTIONS,
            EditorApi.Arg("target", EncodeWire(target)),
            EditorApi.Arg("session", Id.ToString())
        );
        return DecodeJson<IReadOnlyList<GraphContextAction>>(reply);
    }

    public GraphContextActionExecution ExecuteContextAction(string action, GraphContextTarget target)
    {
        var reply = GraphEditor.InvokeJson(
            RouteIds.EDITOR_SESSION_GRAPH_EXECUTE_CONTEXT_ACTION,
            EditorApi.Arg("action", action),
            EditorApi.Arg("target", EncodeWire(target)),
            EditorApi.Arg("session", Id.ToString())
        );
        return GraphJson.DecodeActionExecution(reply);
    }

    public IReadOnlyList<NodeKindDescriptor> SearchEntries(string query)
    {
        var reply = GraphEditor.InvokeJson(
            RouteIds.EDITOR_SESSION_GRAPH_SEARCH_ENTRIES,
            EditorApi.Arg("query", query),
            EditorApi.Arg("session", Id.ToString())
        );
        return DecodeJson<IReadOnlyList<NodeKindDescriptor>>(reply);
    }

    public IReadOnlyList<GraphNodePreviewAnswer> NodePreviews(IReadOnlyList<NodeId>? nodes = null)
    {
        object? encodedNodes = nodes is null
            ? null
            : EditorHostWireValue.List(nodes.Select(node => EditorHostWireValue.String(node.ToString())).ToArray());
        var reply = GraphEditor.InvokeJson(
            RouteIds.EDITOR_SESSION_GRAPH_NODE_PREVIEWS,
            EditorApi.Arg("nodes", encodedNodes),
            EditorApi.Arg("session", Id.ToString())
        );
        return DecodeJson<IReadOnlyList<GraphNodePreviewAnswer>>(reply);
    }

    private static EditorHostWireValue Vec2Wire(Vector2 value) =>
        EditorHostWireValue.List(new[] { EditorHostWireValue.F64(value.X), EditorHostWireValue.F64(value.Y) });

    private static EditorHostWireValue EncodeWire<T>(T value)
    {
        try
        {
            return GraphJson.ToWireValue(GraphJson.SerializeToElement(value));
        }
        catch (Exception ex) when (ex is JsonException or FormatException or InvalidOperationException)
        {
            throw GraphJson.Fail(new GraphEditorError.EncodeRequest(ex.Message), ex.Message, ex);
        }
    }

    private static T DecodeJson<T>(JsonElement value)
    {
        try
        {
            return GraphJson.Deserialize<T>(value);
        }
        catch (Exception ex) when (ex is JsonException or FormatException or InvalidOperationException)
        {
            throw GraphJson.Fail(new GraphEditorError.DecodeResponse(ex.Message), ex.Message, ex);
        }
    }
}
