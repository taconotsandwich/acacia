using Acacia.Editor.Assets;
using Acacia.Engine;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Tilemap3D;
using Xunit;

namespace Acacia.Editor.Tests;

public sealed partial class EditorAssetsTests
{
    [Fact]
    public void WriteTileDataSavesTheTileData3DGridAsOneUndoStep()
    {
        string library =
            OperatingSystem.IsWindows() ? "acacia_editor.dll"
            : OperatingSystem.IsMacOS() ? "libacacia_editor.dylib"
            : "libacacia_editor.so";
        using var registration = NativeEditorHostTransport.RegisterLibraryPathForTesting(
            Path.Combine(AppContext.BaseDirectory, library)
        );
        var transport = new AssetBytesTransport(AssetId.New(), new NativeEditorHostTransport());
        var cell = new Vector3Int(2, 0, -1);
        AssetId id;
        TileCell3D written;
        TileCell3D read;
        BoundsInt writtenBounds;
        BoundsInt readBounds;

        using (EditorApi.InstallNativeHost(transport))
        {
            using var data = new TileData3D();
            data.SetTile(cell, 7, CellOrientation.Identity.RotateX());
            id = EditorAssets.WriteTileData("assets/levels/dungeon.tile-data-3d", data, "Paint dungeon");
            using var saved = TileData3D.FromBytes(EditorAssets.ReadBytes(id));
            (written, writtenBounds) = (data.GetTile(cell), data.CellBounds);
            (read, readBounds) = (saved.GetTile(cell), saved.CellBounds);
        }

        Assert.Equal(transport.Id, id);
        Assert.Equal("assets/levels/dungeon.tile-data-3d", transport.WrittenPath);
        Assert.Equal("Paint dungeon", transport.UndoLabel);
        Assert.Equal(written, read);
        Assert.Equal(writtenBounds, readBounds);
    }
}
