using Acacia.Editor.Assets;
using Acacia.Engine;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Tilemap2D;
using Xunit;

namespace Acacia.Editor.Tests;

public sealed partial class EditorAssetsTests
{
    [Fact]
    public void WriteTileData2DSavesTheGridAsOneUndoStep()
    {
        string library =
            OperatingSystem.IsWindows() ? "acacia_editor.dll"
            : OperatingSystem.IsMacOS() ? "libacacia_editor.dylib"
            : "libacacia_editor.so";
        using var registration = NativeEditorHostTransport.RegisterLibraryPathForTesting(
            Path.Combine(AppContext.BaseDirectory, library)
        );
        var transport = new AssetBytesTransport(AssetId.New(), new NativeEditorHostTransport());
        var cell = new Vector2Int(2, -1);
        var expected = TileCell2D.Transformed(4, true, false, true) with { Tint = 9 };
        AssetId id;
        TileCell2D written;
        TileCell2D read;
        RectInt writtenBounds;
        RectInt readBounds;

        using (EditorApi.InstallNativeHost(transport))
        {
            using var data = new TileData2D();
            data.SetTile(cell, expected);
            id = EditorAssets.WriteTileData2D("assets/levels/overworld.tile-data", data, "Paint overworld");
            using var saved = TileData2D.FromBytes(EditorAssets.ReadBytes(id));
            (written, writtenBounds) = (data.GetTile(cell), data.CellBounds);
            (read, readBounds) = (saved.GetTile(cell), saved.CellBounds);
        }

        Assert.Equal(transport.Id, id);
        Assert.Equal("assets/levels/overworld.tile-data", transport.WrittenPath);
        Assert.Equal("Paint overworld", transport.UndoLabel);
        Assert.Equal(expected, written);
        Assert.Equal(written, read);
        Assert.Equal(writtenBounds, readBounds);
    }
}
