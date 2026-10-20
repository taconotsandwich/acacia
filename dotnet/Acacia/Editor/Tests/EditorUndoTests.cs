using System.Text.Json;
using Acacia.Editor.Undo;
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
            EditorUndo.Execute(new CreateNodeOperation("Add logic", new("Logic", Dimension: Acacia.Engine.NodeDimension.General)));
        }

        using var request = JsonDocument.Parse(transport.Request!);
        var operation = request.RootElement.GetProperty("arguments").GetProperty("operation");
        Assert.Equal("CreateNode", operation.GetProperty("kind").GetString());
        Assert.Equal("Add logic", operation.GetProperty("label").GetString());
        Assert.Equal("Logic", operation.GetProperty("options").GetProperty("name").GetString());
        Assert.Equal("general", operation.GetProperty("options").GetProperty("dimension").GetString());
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
    public void OperationScopeEndsWithTheIdItsBeginReturned()
    {
        var transport = new OperationScopeTransport();

        using (EditorApi.InstallNativeHost(transport))
        {
            using (EditorUndo.BeginOperationScope("Add tile map"))
            {
                using (EditorUndo.BeginOperationScope("Paint tiles"))
                {
                }
            }
        }

        Assert.Equal(
            ["begin 'Add tile map' as 1", "begin 'Paint tiles' as 2", "end 2", "end 1"],
            transport.Calls);
    }

    [Fact]
    public void EndingAScopeTwiceRaisesTheHostError()
    {
        var transport = new OperationScopeTransport();

        using (EditorApi.InstallNativeHost(transport))
        {
            var scope = EditorUndo.BeginOperationScope("Add tile map");
            scope.Dispose();
            var error = Assert.Throws<InvalidOperationException>(scope.Dispose);
            Assert.Contains("is not open", error.Message);
        }
    }

    /// <summary>A host that hands out scope ids and ends only the innermost.</summary>
    private sealed class OperationScopeTransport : IEditorHostTransport
    {
        private readonly Stack<ulong> open = new();
        private ulong lastId;

        public List<string> Calls { get; } = [];

        public string Dispatch(string requestJson)
        {
            using var document = JsonDocument.Parse(requestJson);
            var api = document.RootElement.GetProperty("api").GetString();
            var arguments = document.RootElement.GetProperty("arguments");
            switch (api)
            {
                case "Acacia.Editor.Undo.EditorUndo.BeginOperationScope":
                    lastId++;
                    open.Push(lastId);
                    Calls.Add($"begin '{arguments.GetProperty("label").GetString()}' as {lastId}");
                    return Response(lastId.ToString(), error: null);
                case "Acacia.Editor.Undo.EditorUndo.EndOperationScope":
                    var id = arguments.GetProperty("id").GetUInt64();
                    if (!open.TryPeek(out var innermost) || innermost != id)
                    {
                        return Response("null", $"Undo operation scope {id} is not open.");
                    }

                    open.Pop();
                    Calls.Add($"end {id}");
                    return Response("null", error: null);
                default:
                    throw new InvalidOperationException($"Unexpected route {api}.");
            }
        }

        private static string Response(string valueJson, string? error)
        {
            var errorJson = error is null
                ? "null"
                : JsonSerializer.Serialize(new { kind = "State", message = error });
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
