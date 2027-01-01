using System.Text.Json;
using Acacia.Editor.Assets;
using Acacia.Engine;
using Acacia.Engine.UI;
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
        EditorRevision revision;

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

        Assert.Equal(FieldEditTransport.Revision, revision.ToString());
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

    [Fact]
    public void EditorImage_ValidatesDimensionsLimitsAndCopiesInputSpan()
    {
        byte[] source = [255, 128, 64, 255, 10, 20, 30, 255];
        var image = new EditorImage(2, 1, source);
        source[0] = 0;

        Assert.Equal(2, image.Width);
        Assert.Equal(1, image.Height);
        Assert.Equal(new byte[] { 255, 128, 64, 255, 10, 20, 30, 255 }, image.Pixels.ToArray());

        Assert.Throws<ArgumentOutOfRangeException>(() => new EditorImage(0, 1, ReadOnlySpan<byte>.Empty));
        Assert.Throws<ArgumentOutOfRangeException>(() => new EditorImage(1, 0, ReadOnlySpan<byte>.Empty));
        Assert.Throws<ArgumentOutOfRangeException>(() => new EditorImage(-4, 2, ReadOnlySpan<byte>.Empty));
        Assert.Throws<ArgumentOutOfRangeException>(() => new EditorImage(2, -4, ReadOnlySpan<byte>.Empty));
        // Exceeding the edge or 8 MiB payload limit throws ArgumentOutOfRangeException, not OverflowException.
        Assert.Throws<ArgumentOutOfRangeException>(() => new EditorImage(4097, 1, new byte[4097 * 4]));
        Assert.Throws<ArgumentOutOfRangeException>(() => new EditorImage(1, 4097, new byte[4097 * 4]));
        Assert.Throws<ArgumentOutOfRangeException>(() => new EditorImage(2048, 2048, ReadOnlySpan<byte>.Empty));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            new EditorImage(int.MaxValue, int.MaxValue, ReadOnlySpan<byte>.Empty)
        );
        Assert.Throws<ArgumentException>(() => new EditorImage(2, 2, new byte[12]));
        Assert.Throws<ArgumentException>(() => new EditorImage(1, 1, new byte[8]));
    }

    [Fact]
    public void GetPreview_DecodesImageAssetModelThumbnailAndNullImage()
    {
        var imageId = AssetId.New();
        var modelId = AssetId.New();
        var textId = AssetId.New();
        byte[] thumbBytes = [12, 34, 56, 255, 78, 90, 112, 255];
        byte[] modelBytes = [10, 200, 30, 255];
        var transport = new PreviewTransport(
            new Dictionary<AssetId, string>
            {
                [imageId] = $$"""
                {
                  "asset": "{{imageId}}",
                  "width": 200,
                  "height": 100,
                  "image": {
                    "width": 2,
                    "height": 1,
                    "pixelsBase64": "{{Convert.ToBase64String(thumbBytes)}}"
                  }
                }
                """,
                [modelId] = $$"""
                {
                  "asset": "{{modelId}}",
                  "width": 0,
                  "height": 0,
                  "image": {
                    "width": 1,
                    "height": 1,
                    "pixelsBase64": "{{Convert.ToBase64String(modelBytes)}}"
                  }
                }
                """,
                [textId] = $$"""
                {
                  "asset": "{{textId}}",
                  "width": 0,
                  "height": 0,
                  "image": null
                }
                """,
            }
        );

        using (EditorApi.InstallNativeHost(transport))
        {
            var imagePreview = EditorAssets.GetPreview(imageId);
            Assert.Equal(imageId, imagePreview.Asset);
            Assert.Equal(200, imagePreview.Width);
            Assert.Equal(100, imagePreview.Height);
            Assert.NotNull(imagePreview.Image);
            Assert.Equal(2, imagePreview.Image!.Width);
            Assert.Equal(1, imagePreview.Image.Height);
            Assert.Equal(thumbBytes, imagePreview.Image.Pixels.ToArray());

            var modelPreview = EditorAssets.GetPreview(modelId);
            Assert.Equal(0, modelPreview.Width);
            Assert.Equal(0, modelPreview.Height);
            Assert.NotNull(modelPreview.Image);
            Assert.Equal(1, modelPreview.Image!.Width);
            Assert.Equal(1, modelPreview.Image.Height);
            Assert.Equal(modelBytes, modelPreview.Image.Pixels.ToArray());

            var textPreview = EditorAssets.GetPreview(textId);
            Assert.Equal(0, textPreview.Width);
            Assert.Equal(0, textPreview.Height);
            Assert.Null(textPreview.Image);
        }
    }

    [Fact]
    public void EditorElement_SetImageEditorImage_SendsRoutePayloadAndNullClear()
    {
        const ulong canvas = (1UL << 32) | 4UL;
        const ulong elementBits = (2UL << 32) | 9UL;
        var transport = new SetElementImageTransport();
        var gui = new EditorGui(() => { }, () => { });
        var session = new EditorSurfaceSession(gui);
        session.PresentAndDispatch(canvas, events: null, "test", () => true, documentInstance: 5);
        var element = new EditorElement(gui.Document, new Element(new Entity(canvas), new Entity(elementBits)));
        byte[] pixels = [11, 22, 33, 255, 44, 55, 66, 255];
        var image = new EditorImage(2, 1, pixels);

        using (EditorApi.InstallNativeHost(transport))
        {
            element.SetImage(image);
            element.SetImage((EditorImage?)null);
        }

        Assert.Equal(2, transport.Calls.Count);
        var setArgs = transport.Calls[0];
        Assert.Equal(canvas, setArgs.GetProperty("canvas").GetUInt64());
        Assert.Equal(elementBits, setArgs.GetProperty("element").GetUInt64());
        var wireImage = setArgs.GetProperty("image");
        Assert.Equal(2UL, wireImage.GetProperty("width").GetUInt64());
        Assert.Equal(1UL, wireImage.GetProperty("height").GetUInt64());
        Assert.Equal(Convert.ToBase64String(pixels), wireImage.GetProperty("pixelsBase64").GetString());

        var clearArgs = transport.Calls[1];
        Assert.Equal(canvas, clearArgs.GetProperty("canvas").GetUInt64());
        Assert.Equal(elementBits, clearArgs.GetProperty("element").GetUInt64());
        Assert.Equal(JsonValueKind.Null, clearArgs.GetProperty("image").ValueKind);
    }

    private sealed class PreviewTransport(IReadOnlyDictionary<AssetId, string> previews) : IEditorHostTransport
    {
        public string Dispatch(string requestJson)
        {
            using var document = JsonDocument.Parse(requestJson);
            var api = document.RootElement.GetProperty("api").GetString();
            Assert.Equal(RouteIds.EDITOR_SESSION_ASSETS_GET_PREVIEW, api);
            var id = AssetId.Parse(document.RootElement.GetProperty("arguments").GetProperty("id").GetString()!);
            return $$"""
                {
                  "value": {{previews[id]}},
                  "error": null,
                  "message": "",
                  "refreshHints": []
                }
                """;
        }
    }

    private sealed class SetElementImageTransport : IEditorHostTransport
    {
        public List<JsonElement> Calls { get; } = [];

        public string Dispatch(string requestJson)
        {
            using var document = JsonDocument.Parse(requestJson);
            Assert.Equal(
                RouteIds.EDITOR_WINDOW_UI_SET_ELEMENT_IMAGE,
                document.RootElement.GetProperty("api").GetString()
            );
            Calls.Add(document.RootElement.GetProperty("arguments").Clone());
            return """{"value":null,"error":null,"message":"","refreshHints":[]}""";
        }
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
