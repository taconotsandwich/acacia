using System.Text.Json;
using Acacia.Editor.Undo;
using Acacia.Editor.World;
using Xunit;

namespace Acacia.Editor.Tests;

public sealed class EditorUndoTests
{
    [Fact]
    public void ExecuteSendsTheCompleteOperationToTheHost()
    {
        var transport = new OperationTransport();
        using (EditorApi.InstallNativeHost(transport))
        {
            EditorUndo.Execute(
                new CreateNodeOperation("Add logic", new("Logic", Dimension: Acacia.Engine.NodeDimension.General))
            );
        }

        using var request = JsonDocument.Parse(transport.Request!);
        var operation = request.RootElement.GetProperty("arguments").GetProperty("operation");
        Assert.Equal("CreateNode", operation.GetProperty("kind").GetString());
        Assert.Equal("Add logic", operation.GetProperty("label").GetString());
        Assert.Equal("Logic", operation.GetProperty("options").GetProperty("name").GetString());
        Assert.Equal("general", operation.GetProperty("options").GetProperty("dimension").GetString());
        Assert.Equal(JsonValueKind.Null, operation.GetProperty("node").ValueKind);
    }

    [Fact]
    public void RecordNamesTheNodeACreateOperationMade()
    {
        var transport = new OperationTransport();
        using (EditorApi.InstallNativeHost(transport))
        {
            EditorUndo.Record(
                new CreateNodeOperation(
                    "Add logic",
                    new("Logic", Dimension: Acacia.Engine.NodeDimension.General),
                    new NodeRef("made")
                )
            );
        }

        using var request = JsonDocument.Parse(transport.Request!);
        Assert.Equal("Acacia.Editor.Session.Undo.Record", request.RootElement.GetProperty("api").GetString());
        var operation = request.RootElement.GetProperty("arguments").GetProperty("operation");
        Assert.Equal("made", operation.GetProperty("node").GetString());
    }

    private sealed class OperationTransport : IEditorHostTransport
    {
        public string? Request { get; private set; }

        public string Dispatch(string requestJson)
        {
            Request = requestJson;
            return """{"value":null,"error":null,"message":"","refreshHints":[]}""";
        }
    }

    [Fact]
    public void RecordSendsBackTheSnapshotCaptureReturned()
    {
        const string payload = """{"nodes":"AAEC","parent":null,"indices":[2,3],"siblingOrders":{"a":0,"b":-1}}""";
        var transport = new SnapshotTransport(payload);
        var node = new NodeRef("a");
        using (EditorApi.InstallNativeHost(transport))
        {
            var snapshot = WorldNodes.Capture(node);
            EditorUndo.Record(new DeleteNodeOperation("Delete", node, new(KeepChildren: false), snapshot));
            EditorUndo.Record(
                new ReparentNodeOperation(
                    "Move",
                    node,
                    PreviousParent: null,
                    new NodeRef("b"),
                    new(ReparentMode.KeepWorldTransform),
                    snapshot
                )
            );
            EditorUndo.Record(new RemoveComponentOperation("Remove", node, new("acacia.Sprite", "Sprite"), snapshot));
        }

        using var expected = JsonDocument.Parse(payload);
        Assert.Equal(["a"], transport.Captured);
        Assert.Equal(
            ["DeleteNode", "ReparentNode", "RemoveComponent"],
            transport.Recorded.Select(operation => operation.GetProperty("kind").GetString())
        );
        Assert.All(transport.Recorded, operation =>
            Assert.True(JsonElement.DeepEquals(expected.RootElement, operation.GetProperty("previousSnapshot")))
        );
    }

    [Fact]
    public void AnOperationWithoutASnapshotSendsNone()
    {
        var transport = new SnapshotTransport("null");
        var node = new NodeRef("a");
        using (EditorApi.InstallNativeHost(transport))
        {
            EditorUndo.Record(new DeleteNodeOperation("Delete", node, new(KeepChildren: true)));
            EditorUndo.Record(
                new ReparentNodeOperation("Move", node, null, null, new(ReparentMode.KeepLocalTransform))
            );
            EditorUndo.Record(new RemoveComponentOperation("Remove", node, new("acacia.Sprite", "Sprite")));
        }

        Assert.Equal(3, transport.Recorded.Count);
        Assert.All(transport.Recorded, operation =>
            Assert.Equal(JsonValueKind.Null, operation.GetProperty("previousSnapshot").ValueKind)
        );
    }

    [Fact]
    public void RecordSendsTheBytesADeletedAssetHeld()
    {
        var transport = new SnapshotTransport("null");
        var asset = Acacia.Engine.AssetId.New();
        using (EditorApi.InstallNativeHost(transport))
        {
            EditorUndo.Record(
                new DeleteAssetOperation("Drop notes", asset, "assets/notes/todo.txt", new byte[] { 1, 2, 3 })
            );
            EditorUndo.Record(new DeleteAssetOperation("Drop notes", asset, "assets/notes/todo.txt"));
        }

        Assert.Equal("AQID", transport.Recorded[0].GetProperty("previousBytes").GetString());
        Assert.Equal(JsonValueKind.Null, transport.Recorded[1].GetProperty("previousBytes").ValueKind);
    }

    /// <summary>A host that answers a capture with one payload and keeps what Record sends.</summary>
    private sealed class SnapshotTransport(string payloadJson) : IEditorHostTransport
    {
        public List<string?> Captured { get; } = [];

        public List<JsonElement> Recorded { get; } = [];

        public string Dispatch(string requestJson)
        {
            using var document = JsonDocument.Parse(requestJson);
            var api = document.RootElement.GetProperty("api").GetString();
            var arguments = document.RootElement.GetProperty("arguments");
            switch (api)
            {
                case "Acacia.Editor.Session.WorldNodes.Capture":
                    Captured.Add(arguments.GetProperty("node").GetString());
                    return $$"""{"value":{{payloadJson}},"error":null,"message":"","refreshHints":[]}""";
                case "Acacia.Editor.Session.Undo.Record":
                    Recorded.Add(arguments.GetProperty("operation").Clone());
                    return """{"value":null,"error":null,"message":"","refreshHints":[]}""";
                default:
                    throw new InvalidOperationException($"Unexpected route {api}.");
            }
        }
    }

    [Fact]
    public void OperationScopeEndsWithTheIdItsBeginReturned()
    {
        var transport = new OperationScopeTransport();

        using (EditorApi.InstallNativeHost(transport))
        {
            using (EditorUndo.BeginOperationScope("Add tile map"))
            {
                using (EditorUndo.BeginOperationScope("Paint tiles")) { }
            }
        }

        Assert.Equal(["begin 'Add tile map' as 1", "begin 'Paint tiles' as 2", "end 2", "end 1"], transport.Calls);
    }

    [Fact]
    public void EndingAScopeTwiceRaisesTheHostError()
    {
        var transport = new OperationScopeTransport();

        using (EditorApi.InstallNativeHost(transport))
        {
            var scope = EditorUndo.BeginOperationScope("Add tile map");
            scope.Dispose();
            var error = Assert.Throws<EditorHostException>(scope.Dispose);
            Assert.Equal(EditorHostErrorKind.State, error.Kind);
            Assert.Contains("is not open", error.Message);
        }
    }

    /// <summary>A host that hands out scope ids and ends only the innermost.</summary>
    private sealed class OperationScopeTransport : IEditorHostTransport
    {
        private readonly Stack<ulong> _open = new();
        private ulong _lastId;

        public List<string> Calls { get; } = [];

        public string Dispatch(string requestJson)
        {
            using var document = JsonDocument.Parse(requestJson);
            var api = document.RootElement.GetProperty("api").GetString();
            var arguments = document.RootElement.GetProperty("arguments");
            switch (api)
            {
                case "Acacia.Editor.Session.Undo.BeginOperationScope":
                    _lastId++;
                    _open.Push(_lastId);
                    Calls.Add($"begin '{arguments.GetProperty("label").GetString()}' as {_lastId}");
                    return Response(_lastId.ToString(), error: null);
                case "Acacia.Editor.Session.Undo.EndOperationScope":
                    var id = arguments.GetProperty("id").GetUInt64();
                    if (!_open.TryPeek(out var innermost) || innermost != id)
                    {
                        return Response("null", $"Undo operation scope {id} is not open.");
                    }

                    _open.Pop();
                    Calls.Add($"end {id}");
                    return Response("null", error: null);
                default:
                    throw new InvalidOperationException($"Unexpected route {api}.");
            }
        }

        private static string Response(string valueJson, string? error)
        {
            var errorJson = error is null ? "null" : JsonSerializer.Serialize(new { kind = "State", message = error });
            return $$"""
                {
                  "value": {{valueJson}},
                  "error": {{errorJson}},
                  "message": "",
                  "refreshHints": []
                }
                """;
        }
    }
}
