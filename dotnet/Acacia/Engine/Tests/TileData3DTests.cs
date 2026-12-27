using System.Numerics;
using Acacia.Engine.Input;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Tilemap3D;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// The managed <see cref="TileData3D"/> codec over the native tilemap FFI.
/// The byte layout, the edit rules and the raycast walk are covered in Rust
/// by <c>crates/acacia-tilemap3d/src/tests/tilemap3d/</c>.
/// </summary>
public class TileData3DTests
{
    private static bool Available() =>
        NativeFfiFixture.IsAvailable(
            "tilemap3d.tile-data",
            new[]
            {
                "acacia_tilemap3d_tile_data_new",
                "acacia_tilemap3d_tile_data_decode",
                "acacia_tilemap3d_tile_data_dispose",
                "acacia_tilemap3d_tile_data_encode",
                "acacia_tilemap3d_tile_data_get_cell_bounds",
                "acacia_tilemap3d_tile_data_get_used_cell_count",
                "acacia_tilemap3d_tile_data_get_used_cells",
                "acacia_tilemap3d_tile_data_get_tile",
                "acacia_tilemap3d_tile_data_set_tile",
                "acacia_tilemap3d_tile_data_box_fill",
                "acacia_tilemap3d_tile_data_resize_bounds",
                "acacia_tilemap3d_tile_data_compress_bounds",
                "acacia_tilemap3d_tile_data_raycast",
            }
        );

    private static BoundsInt Box(int x, int y, int z, int w, int h, int d) =>
        new(new Vector3Int(x, y, z), new Vector3Int(w, h, d));

    [Fact]
    public void TileData3DEncodeDecodeRoundTrips()
    {
        if (!Available())
            return;
        using var data = new TileData3D();
        Assert.Equal(default(BoundsInt), data.CellBounds);

        var turned = new CellOrientation(CellAxis.PositiveX, 2);
        data.SetTile(new Vector3Int(2, -1, 5), 7, turned);
        data.SetTile(new Vector3Int(-1, 1, 0), 0);
        Assert.Equal(Box(-1, -1, 0, 4, 3, 6), data.CellBounds);

        using var decoded = TileData3D.FromBytes(data.ToBytes());
        Assert.Equal(Box(-1, -1, 0, 4, 3, 6), decoded.CellBounds);
        Assert.Equal(new TileCell3D(7, turned), decoded.GetTile(new Vector3Int(2, -1, 5)));
        Assert.Equal(new TileCell3D(0, CellOrientation.Identity), decoded.GetTile(new Vector3Int(-1, 1, 0)));
        Assert.True(decoded.GetTile(new Vector3Int(0, 0, 0)).IsEmpty);
        Assert.Equal(TileCell3D.Empty, decoded.GetTile(new Vector3Int(40, 40, 40)));
        Assert.Equal(2, decoded.UsedCellCount);
        Assert.Equal(data.ToBytes(), decoded.ToBytes());
    }

    [Fact]
    public void BoxFillAndUsedCellsCoverTheBox()
    {
        if (!Available())
            return;
        using var data = new TileData3D();
        data.BoxFill(Box(0, 0, 0, 2, 1, 3), 4, CellOrientation.Identity.RotateY());
        Assert.Equal(6, data.UsedCellCount);
        Assert.Equal(Box(0, 0, 0, 2, 1, 3), data.CellBounds);

        var cells = new List<Vector3Int> { new(9, 9, 9) };
        data.GetUsedCells(cells);
        Assert.Equal(Box(0, 0, 0, 2, 1, 3).AllPositionsWithin.OrderBy(Key), cells.OrderBy(Key));

        data.BoxFill(Box(0, 0, 0, 2, 1, 2), -1);
        data.GetUsedCells(cells);
        Assert.Equal(new[] { new Vector3Int(0, 0, 2), new Vector3Int(1, 0, 2) }, cells.OrderBy(Key));
    }

    [Fact]
    public void ResizeAndCompressBoundsKeepTheTilesInside()
    {
        if (!Available())
            return;
        using var data = new TileData3D();
        data.SetTile(new Vector3Int(0, 0, 0), 1);
        data.SetTile(new Vector3Int(3, 2, 1), 2);

        data.ResizeBounds(Box(1, 1, 1, 4, 4, 4));
        Assert.True(data.GetTile(new Vector3Int(0, 0, 0)).IsEmpty);
        Assert.Equal(2, data.GetTile(new Vector3Int(3, 2, 1)).TileId);

        data.CompressBounds();
        Assert.Equal(Box(3, 2, 1, 1, 1, 1), data.CellBounds);

        data.SetTile(new Vector3Int(3, 2, 1), -1);
        data.CompressBounds();
        Assert.Equal(default(BoundsInt), data.CellBounds);
    }

    [Fact]
    public void RaycastFindsTheFirstTileAndTheFaceItEnters()
    {
        if (!Available())
            return;
        using var data = new TileData3D();
        var turned = new CellOrientation(CellAxis.NegativeZ, 1);
        data.SetTile(new Vector3Int(5, 0, 0), 3, turned);
        var origin = new Vector3(0.5f);

        Assert.True(data.Raycast(origin, Vector3.UnitX, Vector3.One, 10f, out CellHit hit));
        Assert.Equal(new Vector3Int(5, 0, 0), hit.Cell);
        Assert.Equal(new Vector3Int(-1, 0, 0), hit.Normal);
        Assert.Equal(4.5f, hit.Distance, 4);
        Assert.Equal(new TileCell3D(3, turned), hit.Value);

        Assert.False(data.Raycast(origin, Vector3.UnitX, Vector3.One, 4.4f, out hit));
        Assert.Equal(default(CellHit), hit);
        Assert.False(data.Raycast(origin, Vector3.UnitX, new Vector3(2f), 8.5f, out _));
        Assert.True(data.Raycast(origin, Vector3.UnitX, Vector3.One, float.PositiveInfinity, out _));
        Assert.False(data.Raycast(origin, Vector3.Zero, Vector3.One, 10f, out _));
    }

    [Fact]
    public void InvalidBytesAndArgumentsAreRefused()
    {
        if (!Available())
            return;
        Assert.Throws<InvalidDataException>(() => TileData3D.FromBytes(new byte[] { 0, 1, 2, 3 }));
        using var data = new TileData3D();
        Assert.Throws<ArgumentOutOfRangeException>(() => data.SetTile(new Vector3Int(0, 0, 0), -2));
        Assert.Throws<ArgumentOutOfRangeException>(() => data.BoxFill(Box(0, 0, 0, 1, 1, 1), -2));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            data.Raycast(new Vector3(float.NaN), Vector3.UnitX, Vector3.One, 1f, out _)
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            data.Raycast(Vector3.Zero, Vector3.UnitX, new Vector3(float.PositiveInfinity), 1f, out _)
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            data.Raycast(Vector3.Zero, Vector3.UnitX, Vector3.One, -1f, out _)
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            data.Raycast(Vector3.Zero, Vector3.UnitX, Vector3.One, float.NaN, out _)
        );
        Assert.Throws<ArgumentNullException>(() => data.GetUsedCells(null!));
        data.Dispose();
        Assert.Throws<ObjectDisposedException>(() => data.CellBounds);
    }

    private static (int, int, int) Key(Vector3Int cell) => (cell.X, cell.Y, cell.Z);
}
