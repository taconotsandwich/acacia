using Acacia.Engine.Mathematics;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// The managed <see cref="BoundsInt"/>: <see cref="RectInt"/>'s semantics in
/// three axes. Each case mirrors a Rust test in
/// <c>crates/acacia-tilemap/src/tests/bounds_int/mod.rs</c>.
/// </summary>
public class BoundsIntTests
{
    private static BoundsInt Box(int x, int y, int z, int w, int h, int d) =>
        new(new Vector3Int(x, y, z), new Vector3Int(w, h, d));

    [Fact]
    public void MaxIsExclusiveAndContainsFollowsIt()
    {
        BoundsInt b = Box(-2, 1, 0, 3, 2, 2);
        Assert.Equal(new Vector3Int(-2, 1, 0), b.Min);
        Assert.Equal(b.Min, b.Position);
        Assert.Equal(new Vector3Int(1, 3, 2), b.Max);
        Assert.True(b.Contains(new Vector3Int(-2, 1, 0)));
        Assert.True(b.Contains(new Vector3Int(0, 2, 1)));
        Assert.False(b.Contains(new Vector3Int(1, 2, 1)));
        Assert.False(b.Contains(new Vector3Int(0, 3, 1)));
        Assert.False(b.Contains(new Vector3Int(0, 2, 2)));
        Assert.False(b.Contains(new Vector3Int(0, 2, -1)));
    }

    [Fact]
    public void UnrepresentableBoxesAreRefused()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => Box(0, 0, 0, 1, 1, -1));
        Assert.Throws<ArgumentOutOfRangeException>(() => Box(0, 0, int.MaxValue, 1, 1, 1));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            BoundsInt.FromMinMax(new Vector3Int(0, 0, int.MinValue), new Vector3Int(1, 1, 1))
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            BoundsInt.FromMinMax(new Vector3Int(0, 0, 2), new Vector3Int(1, 1, 1))
        );
        Assert.Equal(Box(-1, 2, 3, 2, 3, 1), BoundsInt.FromMinMax(new Vector3Int(-1, 2, 3), new Vector3Int(1, 5, 4)));
    }

    [Fact]
    public void EncapsulateGrowsAndAllPositionsWithinIsXFastest()
    {
        Assert.Equal(Box(-4, 7, 2, 1, 1, 1), default(BoundsInt).Encapsulate(new Vector3Int(-4, 7, 2)));
        BoundsInt b = Box(0, 0, 0, 2, 2, 2);
        Assert.Equal(b, b.Encapsulate(new Vector3Int(1, 1, 1)));
        Assert.Equal(Box(0, 0, -3, 2, 5, 5), b.Encapsulate(new Vector3Int(1, 4, -3)));
        Assert.Throws<ArgumentOutOfRangeException>(() => b.Encapsulate(new Vector3Int(0, 0, int.MaxValue)));
        Assert.Throws<ArgumentOutOfRangeException>(() => b.Encapsulate(new Vector3Int(0, 0, int.MinValue)));

        Assert.Equal(
            new[]
            {
                new Vector3Int(-1, 0, 5),
                new Vector3Int(0, 0, 5),
                new Vector3Int(-1, 1, 5),
                new Vector3Int(0, 1, 5),
                new Vector3Int(-1, 0, 6),
                new Vector3Int(0, 0, 6),
                new Vector3Int(-1, 1, 6),
                new Vector3Int(0, 1, 6),
            },
            Box(-1, 0, 5, 2, 2, 2).AllPositionsWithin.ToArray()
        );
    }

    [Fact]
    public void IntersectKeepsTheSharedCells()
    {
        BoundsInt b = Box(0, 0, 0, 4, 3, 2);
        Assert.Equal(Box(2, 1, 1, 2, 2, 1), b.Intersect(Box(2, 1, 1, 5, 5, 5)));
        Assert.Equal(b, b.Intersect(Box(-1, -1, -1, 6, 6, 6)));
        Assert.Equal(default(BoundsInt), b.Intersect(Box(0, 0, 2, 2, 2, 2)));
        Assert.Equal(default(BoundsInt), b.Intersect(Box(1, 1, 1, 2, 2, 0)));
    }

    [Fact]
    public void EmptyBoxesHoldNoCell()
    {
        BoundsInt b = Box(3, 3, 3, 2, 5, 0);
        Assert.True(b.IsEmpty);
        Assert.True(default(BoundsInt).IsEmpty);
        Assert.False(b.Contains(new Vector3Int(3, 3, 3)));
        Assert.Empty(b.AllPositionsWithin);
    }

    [Fact]
    public void ToStringMatchesTheRustDisplay()
    {
        Assert.Equal("BoundsInt(-1, 2, 3, 4, 5, 6)", Box(-1, 2, 3, 4, 5, 6).ToString());
    }
}
