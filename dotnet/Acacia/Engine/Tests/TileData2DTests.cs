using Acacia.Engine.Mathematics;
using Xunit;
using TileData2D = Acacia.Engine.Tilemap2D.TileData2D;

namespace Acacia.Engine.Tests;

/// <summary>
/// The managed <see cref="TileData2D"/> codec over the native tilemap FFI. The
/// byte layout and the edit rules are covered in Rust by
/// <c>crates/acacia-tilemap2d-ffi/tests/integration/ffi/codec.rs</c>.
/// </summary>
public class TileData2DTests
{
    private static bool Available() =>
        NativeFfiFixture.IsAvailable(
            "tilemap.tile-data",
            new[]
            {
                "acacia_tilemap2d_tile_data_new",
                "acacia_tilemap2d_tile_data_decode",
                "acacia_tilemap2d_tile_data_dispose",
                "acacia_tilemap2d_tile_data_encode",
                "acacia_tilemap2d_tile_data_get_cell_bounds",
                "acacia_tilemap2d_tile_data_get_tile",
                "acacia_tilemap2d_tile_data_set_tile",
                "acacia_tilemap2d_tile_data_resize_bounds",
                "acacia_tilemap2d_tile_data_compress_bounds",
            }
        );

    private static RectInt Rect(int x, int y, int w, int h) => new(new Vector2Int(x, y), new Vector2Int(w, h));

    [Fact]
    public void EncodeDecodeRoundTripsCellsAndBounds()
    {
        if (!Available())
            return;
        using var data = new TileData2D();
        Assert.Equal(default(RectInt), data.CellBounds);

        data.SetTile(new Vector2Int(2, -1), 7);
        data.SetTile(new Vector2Int(-1, 1), 0);
        Assert.Equal(Rect(-1, -1, 4, 3), data.CellBounds);

        using var decoded = TileData2D.FromBytes(data.ToBytes());
        Assert.Equal(Rect(-1, -1, 4, 3), decoded.CellBounds);
        Assert.Equal(7, decoded.GetTile(new Vector2Int(2, -1)));
        Assert.Equal(0, decoded.GetTile(new Vector2Int(-1, 1)));
        Assert.Equal(-1, decoded.GetTile(new Vector2Int(0, 0)));
        Assert.Equal(-1, decoded.GetTile(new Vector2Int(40, 40)));
        Assert.Equal(data.ToBytes(), decoded.ToBytes());
    }

    [Fact]
    public void ResizeAndCompressBoundsKeepTheTilesInside()
    {
        if (!Available())
            return;
        using var data = new TileData2D();
        data.SetTile(new Vector2Int(0, 0), 1);
        data.SetTile(new Vector2Int(3, 2), 2);

        data.ResizeBounds(Rect(1, 1, 4, 4));
        Assert.Equal(-1, data.GetTile(new Vector2Int(0, 0)));
        Assert.Equal(2, data.GetTile(new Vector2Int(3, 2)));

        data.CompressBounds();
        Assert.Equal(Rect(3, 2, 1, 1), data.CellBounds);

        data.SetTile(new Vector2Int(3, 2), -1);
        data.CompressBounds();
        Assert.Equal(default(RectInt), data.CellBounds);
    }

    [Fact]
    public void InvalidBytesAndIdsAreRefused()
    {
        if (!Available())
            return;
        Assert.Throws<InvalidDataException>(() => TileData2D.FromBytes(new byte[] { 0, 1, 2, 3 }));
        using var data = new TileData2D();
        Assert.Throws<ArgumentOutOfRangeException>(() => data.SetTile(new Vector2Int(0, 0), -2));
        data.Dispose();
        Assert.Throws<ObjectDisposedException>(() => data.CellBounds);
    }
}
