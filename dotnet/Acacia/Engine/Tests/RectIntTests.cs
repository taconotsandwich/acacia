using Acacia.Engine.Mathematics;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// The managed <see cref="RectInt"/>. Each case mirrors a Rust test in
/// <c>crates/acacia-tilemap/src/tests/rect_int/mod.rs</c>.
/// </summary>
public class RectIntTests
{
    private static RectInt Rect(int x, int y, int w, int h) => new(new Vector2Int(x, y), new Vector2Int(w, h));

    [Fact]
    public void MaxIsExclusiveAndContainsFollowsIt()
    {
        RectInt r = Rect(-2, 1, 3, 2);
        Assert.Equal(new Vector2Int(-2, 1), r.Min);
        Assert.Equal(r.Min, r.Position);
        Assert.Equal(new Vector2Int(1, 3), r.Max);
        Assert.True(r.Contains(new Vector2Int(-2, 1)));
        Assert.True(r.Contains(new Vector2Int(0, 2)));
        Assert.False(r.Contains(new Vector2Int(1, 2)));
        Assert.False(r.Contains(new Vector2Int(0, 3)));
        Assert.False(r.Contains(new Vector2Int(-3, 1)));
    }

    [Fact]
    public void UnrepresentableRectanglesAreRefused()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => Rect(0, 0, -1, 1));
        Assert.Throws<ArgumentOutOfRangeException>(() => Rect(int.MaxValue, 0, 1, 1));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            RectInt.FromMinMax(new Vector2Int(int.MinValue, 0), new Vector2Int(1, 1))
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            RectInt.FromMinMax(new Vector2Int(2, 0), new Vector2Int(1, 1))
        );
        Assert.Equal(Rect(-1, 2, 2, 3), RectInt.FromMinMax(new Vector2Int(-1, 2), new Vector2Int(1, 5)));
    }

    [Fact]
    public void AllPositionsWithinIsXFastest()
    {
        Vector2Int[] cells = Rect(-1, -1, 3, 2).AllPositionsWithin.ToArray();
        Assert.Equal(
            new[]
            {
                new Vector2Int(-1, -1),
                new Vector2Int(0, -1),
                new Vector2Int(1, -1),
                new Vector2Int(-1, 0),
                new Vector2Int(0, 0),
                new Vector2Int(1, 0),
            },
            cells
        );
    }

    [Fact]
    public void EncapsulateGrowsToHoldTheCell()
    {
        Assert.Equal(Rect(-4, 7, 1, 1), default(RectInt).Encapsulate(new Vector2Int(-4, 7)));
        RectInt r = Rect(0, 0, 2, 2);
        Assert.Equal(r, r.Encapsulate(new Vector2Int(1, 1)));
        Assert.Equal(Rect(-3, 0, 5, 5), r.Encapsulate(new Vector2Int(-3, 4)));
        Assert.Throws<ArgumentOutOfRangeException>(() => r.Encapsulate(new Vector2Int(int.MaxValue, 0)));
        Assert.Throws<ArgumentOutOfRangeException>(() => r.Encapsulate(new Vector2Int(int.MinValue, 0)));
    }

    [Fact]
    public void IntersectKeepsTheSharedCells()
    {
        RectInt r = Rect(0, 0, 4, 3);
        Assert.Equal(Rect(2, 1, 2, 2), r.Intersect(Rect(2, 1, 5, 5)));
        Assert.Equal(r, r.Intersect(Rect(-1, -1, 6, 6)));
        Assert.Equal(default(RectInt), r.Intersect(Rect(4, 0, 2, 2)));
        Assert.Equal(default(RectInt), r.Intersect(Rect(1, 1, 0, 2)));
        Assert.Equal(default(RectInt), Rect(int.MaxValue - 1, 0, 1, 1).Intersect(Rect(int.MinValue, 0, 1, 1)));
    }

    [Fact]
    public void EmptyRectanglesHoldNoCell()
    {
        RectInt r = Rect(3, 3, 0, 5);
        Assert.True(r.IsEmpty);
        Assert.True(default(RectInt).IsEmpty);
        Assert.False(r.Contains(new Vector2Int(3, 3)));
        Assert.Empty(r.AllPositionsWithin);
    }

    [Fact]
    public void ToStringMatchesTheRustDisplay()
    {
        Assert.Equal("RectInt(-1, 2, 3, 4)", Rect(-1, 2, 3, 4).ToString());
    }
}
