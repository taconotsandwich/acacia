using System.Text.Json;
using Acacia.Engine;

namespace Acacia.Editor.Graphs;

/// <summary>Entry point for opening, listing, activating, and embedding editor graph sessions.</summary>
public static class GraphEditor
{
    public static GraphSessionHandle Open(AssetId assetId)
    {
        var reply = InvokeJson(RouteIds.EDITOR_SESSION_GRAPH_OPEN, EditorApi.Arg("asset", assetId.ToString()));
        var snapshot = GraphJson.DecodeSnapshot(reply);
        if (snapshot.SessionId is not { } sessionId)
        {
            throw GraphJson.Fail(
                new GraphEditorError.MissingField("sessionId"),
                "Graph route response is missing field 'sessionId'."
            );
        }

        return new GraphSessionHandle(sessionId, snapshot.AssetId);
    }

    public static GraphSessionHandle OpenNew(AssetId assetId)
    {
        var reply = InvokeJson(RouteIds.EDITOR_SESSION_GRAPH_OPEN_NEW, EditorApi.Arg("asset", assetId.ToString()));
        var snapshot = GraphJson.DecodeSnapshot(reply);
        if (snapshot.SessionId is not { } sessionId)
        {
            throw GraphJson.Fail(
                new GraphEditorError.MissingField("sessionId"),
                "Graph route response is missing field 'sessionId'."
            );
        }

        return new GraphSessionHandle(sessionId, snapshot.AssetId);
    }

    public static GraphSessionHandle CreateFromTemplate(string template, string name)
    {
        var reply = InvokeJson(
            RouteIds.EDITOR_SESSION_GRAPH_CREATE_FROM_TEMPLATE,
            EditorApi.Arg("template", template),
            EditorApi.Arg("name", name)
        );
        var sessionId = GraphJson.ParseSessionId(reply, "sessionId");
        var assetId = GraphJson.ParseAssetId(reply, "assetId");
        return new GraphSessionHandle(sessionId, assetId);
    }

    public static IReadOnlyList<GraphSessionSummary> OpenSessions()
    {
        var reply = InvokeJson(RouteIds.EDITOR_SESSION_GRAPH_LIST_SESSIONS);
        return GraphJson.DecodeSessionSummaries(reply);
    }

    public static GraphSessionHandle? ActiveSession()
    {
        var reply = InvokeJson(RouteIds.EDITOR_SESSION_GRAPH_LIST_SESSIONS);
        if (!reply.TryGetProperty("activeSessionId", out var activeProp) || activeProp.ValueKind == JsonValueKind.Null)
        {
            return null;
        }

        if (activeProp.ValueKind != JsonValueKind.String)
        {
            throw GraphJson.Fail(
                new GraphEditorError.UnexpectedValue("activeSessionId"),
                "Graph route response has an unexpected value for 'activeSessionId'."
            );
        }

        var raw = activeProp.GetString() ?? string.Empty;
        if (!GraphSessionId.TryParse(raw, out var activeId))
        {
            throw GraphJson.Fail(new GraphEditorError.InvalidSessionId(raw), $"Invalid graph session id '{raw}'.");
        }

        var summaries = GraphJson.DecodeSessionSummaries(reply);
        foreach (var summary in summaries)
        {
            if (summary.SessionId == activeId)
            {
                return new GraphSessionHandle(summary.SessionId, summary.AssetId);
            }
        }

        return null;
    }

    public static GraphEditorSnapshot SetActiveSession(GraphSessionId session)
    {
        var reply = InvokeJson(
            RouteIds.EDITOR_SESSION_GRAPH_SET_ACTIVE_SESSION,
            EditorApi.Arg("session", session.ToString())
        );
        return GraphJson.DecodeSnapshot(reply);
    }

    public static GraphEditorSnapshot EmbedInWindow(GraphSessionId session, string windowId)
    {
        var reply = InvokeJson(
            RouteIds.EDITOR_SESSION_GRAPH_EMBED_IN_WINDOW,
            EditorApi.Arg("session", session.ToString()),
            EditorApi.Arg("window", windowId)
        );
        return GraphJson.DecodeSnapshot(reply);
    }

    internal static JsonElement InvokeJson(string route, params EditorApiArgument[] arguments)
    {
        try
        {
            var wire = EditorApi.Invoke<EditorHostWireValue?>(route, arguments);
            if (wire is null)
            {
                using var nullDoc = JsonDocument.Parse("null");
                return nullDoc.RootElement.Clone();
            }

            return GraphJson.ToJsonElement(wire);
        }
        catch (EditorBridgeUnavailableException)
        {
            throw;
        }
        catch (GraphEditorException)
        {
            throw;
        }
        catch (Exception ex)
        {
            throw GraphJson.Fail(new GraphEditorError.EditorContext(ex.Message), ex.Message, ex);
        }
    }

    internal static void InvokeVoid(string route, params EditorApiArgument[] arguments)
    {
        try
        {
            EditorApi.Invoke(route, arguments);
        }
        catch (EditorBridgeUnavailableException)
        {
            throw;
        }
        catch (GraphEditorException)
        {
            throw;
        }
        catch (Exception ex)
        {
            throw GraphJson.Fail(new GraphEditorError.EditorContext(ex.Message), ex.Message, ex);
        }
    }
}
