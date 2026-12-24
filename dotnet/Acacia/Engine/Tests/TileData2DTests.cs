using Acacia.Engine.Mathematics;
using Xunit;
using TileCell2D = Acacia.Engine.Tilemap2D.TileCell2D;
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

        data.SetTile(new Vector2Int(2, -1), new TileCell2D(7));
        data.SetTile(new Vector2Int(-1, 1), new TileCell2D(0));
        Assert.Equal(Rect(-1, -1, 4, 3), data.CellBounds);

        using var decoded = TileData2D.FromBytes(data.ToBytes());
        Assert.Equal(Rect(-1, -1, 4, 3), decoded.CellBounds);
        Assert.Equal(new TileCell2D(7), decoded.GetTile(new Vector2Int(2, -1)));
        Assert.Equal(new TileCell2D(0), decoded.GetTile(new Vector2Int(-1, 1)));
        Assert.Equal(TileCell2D.Empty, decoded.GetTile(new Vector2Int(0, 0)));
        Assert.Equal(TileCell2D.Empty, decoded.GetTile(new Vector2Int(40, 40)));
        Assert.Equal(data.ToBytes(), decoded.ToBytes());
    }

    [Fact]
    public void EachFlipCrossesTheNativeBoundaryAndTheBytes()
    {
        if (!Available())
            return;
        TileCell2D[] cells =
        {
            TileCell2D.Transformed(1, true, false, false),
            TileCell2D.Transformed(2, false, true, false),
            TileCell2D.Transformed(3, false, false, true),
            TileCell2D.Transformed(4, true, true, true),
        };
        using var data = new TileData2D();
        for (int x = 0; x < cells.Length; x++)
            data.SetTile(new Vector2Int(x, 0), cells[x]);

        using var decoded = TileData2D.FromBytes(data.ToBytes());
        for (int x = 0; x < cells.Length; x++)
        {
            Assert.Equal(cells[x], data.GetTile(new Vector2Int(x, 0)));
            Assert.Equal(cells[x], decoded.GetTile(new Vector2Int(x, 0)));
        }

        data.SetTile(new Vector2Int(0, 0), TileCell2D.Empty);
        Assert.Equal(TileCell2D.Empty, data.GetTile(new Vector2Int(0, 0)));
    }

    [Fact]
    public void EachTintCrossesTheNativeBoundaryAndTheBytes()
    {
        if (!Available())
            return;
        TileCell2D[] cells =
        {
            new TileCell2D(1) with
            {
                Tint = 1,
            },
            TileCell2D.Transformed(2, true, false, true) with
            {
                Tint = 128,
            },
            new TileCell2D(3) with
            {
                Tint = 255,
            },
        };
        using var data = new TileData2D();
        for (int x = 0; x < cells.Length; x++)
            data.SetTile(new Vector2Int(x, 0), cells[x]);

        using var decoded = TileData2D.FromBytes(data.ToBytes());
        for (int x = 0; x < cells.Length; x++)
        {
            Assert.Equal(cells[x], data.GetTile(new Vector2Int(x, 0)));
            Assert.Equal(cells[x], decoded.GetTile(new Vector2Int(x, 0)));
        }
    }

    [Fact]
    public void ResizeAndCompressBoundsKeepTheTilesInside()
    {
        if (!Available())
            return;
        using var data = new TileData2D();
        data.SetTile(new Vector2Int(0, 0), new TileCell2D(1));
        data.SetTile(new Vector2Int(3, 2), new TileCell2D(2));

        data.ResizeBounds(Rect(1, 1, 4, 4));
        Assert.Equal(TileCell2D.Empty, data.GetTile(new Vector2Int(0, 0)));
        Assert.Equal(new TileCell2D(2), data.GetTile(new Vector2Int(3, 2)));

        data.CompressBounds();
        Assert.Equal(Rect(3, 2, 1, 1), data.CellBounds);

        data.SetTile(new Vector2Int(3, 2), TileCell2D.Empty);
        data.CompressBounds();
        Assert.Equal(default(RectInt), data.CellBounds);
    }

    [Fact]
    public void InvalidBytesAndDisposedDataAreRefused()
    {
        if (!Available())
            return;
        Assert.Throws<InvalidDataException>(() => TileData2D.FromBytes(new byte[] { 0, 1, 2, 3 }));
        using var data = new TileData2D();
        data.Dispose();
        Assert.Throws<ObjectDisposedException>(() => data.SetTile(new Vector2Int(0, 0), new TileCell2D(1)));
        Assert.Throws<ObjectDisposedException>(() => data.GetTile(new Vector2Int(0, 0)));
        Assert.Throws<ObjectDisposedException>(() => data.CellBounds);
    }
}
