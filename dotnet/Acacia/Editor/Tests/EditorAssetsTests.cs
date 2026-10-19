using System.Text.Json;
using Acacia.Editor.Assets;
using Acacia.Engine;
using Xunit;

namespace Acacia.Editor.Tests;

public sealed class EditorAssetsTests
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
            id = EditorAssets.WriteBytes("assets/levels/cells.tile-data-3d", written, "Paint tiles");
            read = EditorAssets.ReadBytes(id);
        }

        Assert.Equal(transport.Id, id);
        Assert.Equal(written, read);
        Assert.Equal("assets/levels/cells.tile-data-3d", transport.WrittenPath);
        Assert.Equal("Paint tiles", transport.UndoLabel);
    }

    /// <summary>A host that keeps the bytes of one written asset.</summary>
    private sealed class AssetBytesTransport(AssetId id) : IEditorHostTransport
    {
        private string? storedBytes;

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
                case "Acacia.Editor.Assets.EditorAssets.WriteBytes":
                    WrittenPath = arguments.GetProperty("path").GetString();
                    UndoLabel = arguments.GetProperty("undoLabel").GetString();
                    storedBytes = arguments.GetProperty("bytes").GetString();
                    return Success(Id.ToString());
                case "Acacia.Editor.Assets.EditorAssets.ReadBytes":
                    Assert.Equal(Id.ToString(), arguments.GetProperty("id").GetString());
                    return Success(storedBytes);
                default:
                    throw new InvalidOperationException($"Unexpected route {api}.");
            }
        }

        private static string Success(string? value) =>
            $$"""
            {
              "value": {{JsonSerializer.Serialize(value)}},
              "error": null,
              "message": "",
              "refreshHints": []
            }
            """;
    }
}
