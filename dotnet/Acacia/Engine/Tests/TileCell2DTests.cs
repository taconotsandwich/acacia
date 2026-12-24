using System.Numerics;
using Xunit;
using TileCell2D = Acacia.Engine.Tilemap2D.TileCell2D;

namespace Acacia.Engine.Tests;

/// <summary>
/// The managed <see cref="TileCell2D"/> value: its ids, its flips and tint,
/// the flip bits it crosses the native boundary with, and the point transform
/// the Rust <c>TileCell2D::transform_point</c> applies.
/// </summary>
public class TileCell2DTests
{
    [Fact]
    public void TheEmptyCellHasNoTileAndNoFlips()
    {
        TileCell2D empty = TileCell2D.Empty;
        Assert.Equal(-1, empty.TileId);
        Assert.True(empty.IsEmpty);
        Assert.False(empty.FlipHorizontal);
        Assert.False(empty.FlipVertical);
        Assert.False(empty.FlipDiagonal);
        Assert.Equal(empty, default);
        Assert.Equal(empty, new TileCell2D(-1));
        Assert.Equal(empty, TileCell2D.Transformed(-1, false, false, false));
    }

    [Fact]
    public void AnIdWithoutFlipsIsAnUntransformedTile()
    {
        var tile = new TileCell2D(0);
        Assert.Equal(0, tile.TileId);
        Assert.False(tile.IsEmpty);
        Assert.False(tile.FlipHorizontal);
        Assert.False(tile.FlipVertical);
        Assert.False(tile.FlipDiagonal);
        Assert.Equal(tile, TileCell2D.Transformed(0, false, false, false));
        Assert.NotEqual(TileCell2D.Empty, tile);
        Assert.Equal(int.MaxValue, new TileCell2D(int.MaxValue).TileId);
    }

    [Fact]
    public void EachFlipIsKeptOnItsOwn()
    {
        TileCell2D horizontal = TileCell2D.Transformed(3, true, false, false);
        TileCell2D vertical = TileCell2D.Transformed(3, false, true, false);
        TileCell2D diagonal = TileCell2D.Transformed(3, false, false, true);

        Assert.Equal((3, true, false, false), Parts(horizontal));
        Assert.Equal((3, false, true, false), Parts(vertical));
        Assert.Equal((3, false, false, true), Parts(diagonal));
        Assert.NotEqual(horizontal, vertical);
        Assert.NotEqual(vertical, diagonal);
        Assert.NotEqual(new TileCell2D(3), horizontal);
    }

    [Fact]
    public void FlipsCrossTheBoundaryAsBits()
    {
        Assert.Equal(0, new TileCell2D(2).Flips);
        Assert.Equal(1, TileCell2D.Transformed(2, true, false, false).Flips);
        Assert.Equal(2, TileCell2D.Transformed(2, false, true, false).Flips);
        Assert.Equal(4, TileCell2D.Transformed(2, false, false, true).Flips);
        Assert.Equal(7, TileCell2D.Transformed(2, true, true, true).Flips);
        Assert.Equal(0, TileCell2D.Empty.Flips);

        for (byte flips = 0; flips < 8; flips++)
            Assert.Equal(flips, TileCell2D.FromNative(5, flips, 0).Flips);
        Assert.Equal(TileCell2D.Transformed(5, true, false, true), TileCell2D.FromNative(5, 5, 0));
        Assert.Equal(TileCell2D.Empty, TileCell2D.FromNative(-1, 0, 0));
    }

    [Fact]
    public void TheTintIsKeptBesideTheTileAndItsFlips()
    {
        TileCell2D flipped = TileCell2D.Transformed(9, true, false, true);
        Assert.Equal((byte)0, flipped.Tint);
        TileCell2D tinted = flipped with { Tint = 200 };
        Assert.Equal((byte)200, tinted.Tint);
        Assert.Equal((9, true, false, true), Parts(tinted));
        Assert.NotEqual(flipped, tinted);
        Assert.Equal(flipped, tinted with { Tint = 0 });
        Assert.Equal(tinted, TileCell2D.FromNative(9, 5, 200));
        Assert.Equal((byte)255, (new TileCell2D(0) with { Tint = 255 }).Tint);
    }

    [Fact]
    public void AnEmptyCellIgnoresATint()
    {
        TileCell2D tinted = TileCell2D.Empty with { Tint = 7 };
        Assert.Equal(TileCell2D.Empty, tinted);
        Assert.Equal((byte)0, tinted.Tint);
        Assert.Equal(TileCell2D.Empty, default(TileCell2D) with { Tint = 1 });
        Assert.Equal(TileCell2D.Empty, TileCell2D.FromNative(-1, 0, 9));
    }

    [Fact]
    public void InvalidCellsAreRefused()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => new TileCell2D(-2));
        Assert.Throws<ArgumentOutOfRangeException>(() => TileCell2D.Transformed(int.MinValue, false, false, false));
        Assert.Throws<ArgumentException>(() => TileCell2D.Transformed(-1, true, false, false));
        Assert.Throws<ArgumentException>(() => TileCell2D.Transformed(-1, false, true, false));
        Assert.Throws<ArgumentException>(() => TileCell2D.Transformed(-1, false, false, true));
    }

    [Fact]
    public void TransformPointFlipsDiagonallyThenHorizontallyThenVertically()
    {
        var point = new Vector2(0.25f, 0.75f);
        Assert.Equal(point, new TileCell2D(1).TransformPoint(point));
        Assert.Equal(new Vector2(0.75f, 0.75f), TileCell2D.Transformed(1, true, false, false).TransformPoint(point));
        Assert.Equal(new Vector2(0.25f, 0.25f), TileCell2D.Transformed(1, false, true, false).TransformPoint(point));
        Assert.Equal(new Vector2(0.75f, 0.25f), TileCell2D.Transformed(1, false, false, true).TransformPoint(point));
        // Diagonal swaps first: (0.75, 0.25), then horizontal mirrors x.
        Assert.Equal(new Vector2(0.25f, 0.25f), TileCell2D.Transformed(1, true, false, true).TransformPoint(point));
        // Diagonal swaps first: (0.75, 0.25), then vertical mirrors y.
        Assert.Equal(new Vector2(0.75f, 0.75f), TileCell2D.Transformed(1, false, true, true).TransformPoint(point));
        Assert.Equal(new Vector2(0.25f, 0.75f), TileCell2D.Transformed(1, true, true, true).TransformPoint(point));
    }

    private static (int, bool, bool, bool) Parts(TileCell2D cell) =>
        (cell.TileId, cell.FlipHorizontal, cell.FlipVertical, cell.FlipDiagonal);
}
