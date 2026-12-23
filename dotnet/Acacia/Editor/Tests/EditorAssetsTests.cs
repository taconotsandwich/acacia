using System.Text.Json;
using Acacia.Editor.Assets;
using Acacia.Engine;
using Xunit;

namespace Acacia.Editor.Tests;

public sealed partial class EditorAssetsTests
{
    [Fact]
    public void ReadBytesReturnsWhatWriteBytesWrote()
    {
        var transport = new AssetBytesTransport(AssetId.New());
        byte[] written = [0, 1, 2, 127, 128, 250, 255];
        AssetId id;
        byte[] read;

        using (EditorApi.InstallNativeHost(transport))
        {
            id = EditorAssets.WriteBytes("assets/levels/cells.acaciadata", written, "Paint tiles");
            read = EditorAssets.ReadBytes(id);
        }

        Assert.Equal(transport.Id, id);
        Assert.Equal(written, read);
        Assert.Equal("assets/levels/cells.acaciadata", transport.WrittenPath);
        Assert.Equal("Paint tiles", transport.UndoLabel);
    }

    [Fact]
    public void EditFieldsSendsEachEditAgainstTheRevisionItRead()
    {
        var transport = new FieldEditTransport();
        var id = AssetId.New();
        string revision;

        using (EditorApi.InstallNativeHost(transport))
        {
            revision = EditorAssets.GetSourceRevision(id);
            EditorAssets.EditFields(
                id,
                revision,
                "Add a wave",
                [
                    AssetFieldEdit.Add("waves"),
                    AssetFieldEdit.Set("waves[1].enemy", "bat"),
                    AssetFieldEdit.Move("waves", 1, 0),
                    AssetFieldEdit.Remove("tags", 2),
                ]
            );
        }

        Assert.Equal(FieldEditTransport.Revision, revision);
        var arguments = transport.EditArguments!.Value;
        Assert.Equal(id.ToString(), arguments.GetProperty("id").GetString());
        Assert.Equal(FieldEditTransport.Revision, arguments.GetProperty("revision").GetString());
        Assert.Equal("Add a wave", arguments.GetProperty("undoLabel").GetString());
        var edits = arguments.GetProperty("edits").EnumerateArray().ToArray();
        Assert.Equal(4, edits.Length);
        Assert.Equal("add", edits[0].GetProperty("op").GetString());
        Assert.Equal("waves[1].enemy", edits[1].GetProperty("path").GetString());
        Assert.Equal("bat", edits[1].GetProperty("value").GetString());
        Assert.Equal(JsonValueKind.Null, edits[1].GetProperty("op").ValueKind);
        Assert.Equal("move", edits[2].GetProperty("op").GetString());
        Assert.Equal(1, edits[2].GetProperty("index").GetInt32());
        Assert.Equal(0, edits[2].GetProperty("to").GetInt32());
        Assert.Equal("remove", edits[3].GetProperty("op").GetString());
        Assert.Equal(2, edits[3].GetProperty("index").GetInt32());
    }

    /// <summary>A host that answers a revision and keeps the field edits sent to it.</summary>
    private sealed class FieldEditTransport : IEditorHostTransport
    {
        public const string Revision = "0f343b0931126a20f133d67c2b018a3b5b6d9cdd0ab5f1d06e66f9a9e8d6e8a4";

        public JsonElement? EditArguments { get; private set; }

        public string Dispatch(string requestJson)
        {
            using var document = JsonDocument.Parse(requestJson);
            var api = document.RootElement.GetProperty("api").GetString();
            var arguments = document.RootElement.GetProperty("arguments");
            switch (api)
            {
                case "Acacia.Editor.Session.Assets.GetSourceRevision":
                    return Response(JsonSerializer.Serialize(Revision));
                case "Acacia.Editor.Session.Assets.EditFields":
                    EditArguments = arguments.Clone();
                    return Response("null");
                default:
                    throw new InvalidOperationException($"Unexpected route {api}.");
            }
        }

        private static string Response(string value) => $$"""
            {
              "value": {{value}},
              "error": null,
              "message": "",
              "refreshHints": []
            }
            """;
    }

    /// <summary>
    /// A host that keeps the bytes of one written asset, and passes every other route to
    /// <paramref name="others"/> when one is given.
    /// </summary>
    private sealed class AssetBytesTransport(AssetId id, IEditorHostTransport? others = null) : IEditorHostTransport
    {
        private string? _storedBytes;

        public AssetId Id { get; } = id;

        public string? WrittenPath { get; private set; }

        public string? UndoLabel { get; private set; }

        public string Dispatch(string requestJson)
        {
            using var document = JsonDocument.Parse(requestJson);
            var api = document.RootElement.GetProperty("api").GetString();
            var arguments = document.RootElement.GetProperty("arguments");
            switch (api)
            {
                case "Acacia.Editor.Session.Assets.WriteBytes":
                    WrittenPath = arguments.GetProperty("path").GetString();
                    UndoLabel = arguments.GetProperty("undoLabel").GetString();
                    _storedBytes = arguments.GetProperty("bytes").GetString();
                    return Success(Id.ToString());
                case "Acacia.Editor.Session.Assets.ReadBytes":
                    Assert.Equal(Id.ToString(), arguments.GetProperty("id").GetString());
                    return Success(_storedBytes);
                default:
                    return others?.Dispatch(requestJson)
                        ?? throw new InvalidOperationException($"Unexpected route {api}.");
            }
        }

        private static string Success(string? value) => $$"""
            {
              "value": {{JsonSerializer.Serialize(value)}},
              "error": null,
              "message": "",
              "refreshHints": []
            }
            """;
    }
}
