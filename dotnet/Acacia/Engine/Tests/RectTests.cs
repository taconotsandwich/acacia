using System.Numerics;
using Acacia.Engine.Mathematics;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// The managed <see cref="Rect"/>. Each case mirrors a Rust test in
/// <c>crates/acacia-core/src/tests/rect/mod.rs</c>.
/// </summary>
public class RectTests
{
    [Fact]
    public void CornersCenterAndQueries()
    {
        var r = new Rect(2f, 3f, 4f, 6f);
        Assert.Equal(new Vector2(2f, 3f), r.Position);
        Assert.Equal(new Vector2(4f, 6f), r.Size);
        Assert.Equal(new Vector2(2f, 3f), r.Min);
        Assert.Equal(new Vector2(6f, 9f), r.Max);
        Assert.Equal(new Vector2(4f, 6f), r.Center);

        Assert.True(r.Contains(new Vector2(2f, 3f)));
        Assert.True(r.Contains(new Vector2(6f, 9f)));
        Assert.False(r.Contains(new Vector2(6.1f, 5f)));

        Assert.True(r.Intersects(new Rect(5f, 8f, 2f, 2f)));
        Assert.False(r.Intersects(new Rect(10f, 10f, 1f, 1f)));
        Assert.Equal(r, Rect.FromMinMax(new Vector2(2f, 3f), new Vector2(6f, 9f)));
        Assert.Equal("Rect(2.00, 3.00, 4.00, 6.00)", r.ToString());
    }

    [Fact]
    public void IntersectsUpToTheOtherFarEdge()
    {
        var other = new Rect(1f, 1f, 2f, 2f);

        Assert.True(new Rect(2.5f, 2.5f, 1f, 1f).Intersects(other));
        Assert.True(new Rect(3f, 3f, 1f, 1f).Intersects(other));
        Assert.False(new Rect(3.5f, 1f, 1f, 1f).Intersects(other));
        Assert.False(new Rect(1f, 3.5f, 1f, 1f).Intersects(other));
        Assert.False(new Rect(-0.5f, 1f, 1f, 1f).Intersects(other));
        Assert.False(new Rect(1f, -0.5f, 1f, 1f).Intersects(other));
    }

    [Fact]
    public void FromCenterSizeAndHalfExtentsRoundTrip()
    {
        var r = Rect.FromCenterSize(new Vector2(10f, 20f), new Vector2(4f, 6f));
        Assert.Equal(new Vector2(8f, 17f), r.Min);
        Assert.Equal(new Vector2(12f, 23f), r.Max);
        Assert.Equal(new Vector2(10f, 20f), r.Center);
        Assert.Equal(new Vector2(4f, 6f), r.Size);
        Assert.Equal(new Vector2(2f, 3f), r.HalfExtents);
        Assert.Equal(24f, r.Area);
        Assert.Equal(new Rect(0f, -1f, 2f, 4f), Rect.FromCenterHalfExtents(new Vector2(1f, 1f), new Vector2(1f, 2f)));
    }

    [Fact]
    public void ContainsAndIntersectsEdges()
    {
        var r = Rect.FromMinMax(Vector2.Zero, new Vector2(10f, 10f));
        Assert.True(r.Contains(new Vector2(5f, 5f)));
        Assert.True(r.Contains(new Vector2(10f, 5f)));
        Assert.True(r.ContainsHalfOpen(new Vector2(5f, 5f)));
        Assert.True(r.ContainsHalfOpen(new Vector2(0f, 0f)));
        Assert.False(r.ContainsHalfOpen(new Vector2(10f, 5f)));
        Assert.False(r.ContainsHalfOpen(new Vector2(5f, 10f)));
        Assert.False(r.Contains(new Vector2(-1f, 5f)));

        var touching = Rect.FromMinMax(new Vector2(10f, 0f), new Vector2(15f, 10f));
        Assert.True(r.Intersects(touching));
        Assert.False(r.IntersectsOpen(touching));

        var overlapping = Rect.FromMinMax(new Vector2(5f, 5f), new Vector2(15f, 15f));
        Assert.True(r.Intersects(overlapping));
        Assert.True(r.IntersectsOpen(overlapping));

        var far = Rect.FromMinMax(new Vector2(20f, 20f), new Vector2(30f, 30f));
        Assert.False(r.Intersects(far));
        Assert.False(r.IntersectsOpen(far));
    }

    [Fact]
    public void CircleClosestPointAndMerges()
    {
        var r = Rect.FromMinMax(Vector2.Zero, Vector2.One);
        Assert.True(r.IntersectsCircle(new Vector2(1.5f, 0.5f), 0.5f));
        Assert.False(r.IntersectsCircle(new Vector2(1.5f, 0.5f), 0.49f));
        Assert.True(r.IntersectsCircle(new Vector2(0.5f, 0.5f), 0f));
        Assert.False(r.IntersectsCircle(new Vector2(1.5f, 0.5f), 0f));
        Assert.Equal(new Vector2(1f, 0f), r.ClosestPoint(new Vector2(3f, -2f)));
        Assert.Equal(new Vector2(0.25f, 0.5f), r.ClosestPoint(new Vector2(0.25f, 0.5f)));

        Assert.Equal(
            Rect.FromMinMax(new Vector2(-2f, 0f), new Vector2(1f, 3f)),
            r.MergedWithPoint(new Vector2(-2f, 3f))
        );
        var other = Rect.FromMinMax(new Vector2(2f, -1f), new Vector2(3f, 0.5f));
        Assert.Equal(Rect.FromMinMax(new Vector2(0f, -1f), new Vector2(3f, 1f)), r.Union(other));
    }

    [Fact]
    public void NegativeSizeIsEmptyAndOverlapsNothing()
    {
        var empty = new Rect(5f, 5f, -2f, 1f);
        var everything = new Rect(-100f, -100f, 200f, 200f);
        Assert.True(empty.IsEmpty);
        Assert.False(Rect.Zero.IsEmpty);
        Assert.True(new Rect(0f, 0f, 1f, -1f).IsEmpty);
        Assert.Equal(0f, empty.Area);
        Assert.False(empty.Intersects(everything));
        Assert.False(everything.Intersects(empty));
        Assert.False(empty.IntersectsOpen(everything));
        Assert.False(everything.IntersectsOpen(empty));
        Assert.False(empty.IntersectsCircle(new Vector2(4f, 5.5f), 10f));
        Assert.False(empty.Contains(new Vector2(4f, 5.5f)));
        Assert.False(empty.ContainsHalfOpen(new Vector2(4f, 5.5f)));

        Assert.Equal(everything, empty.Union(everything));
        Assert.Equal(everything, everything.Union(empty));
        Assert.Equal(
            Rect.FromMinMax(new Vector2(1f, 2f), new Vector2(1f, 2f)),
            empty.MergedWithPoint(new Vector2(1f, 2f))
        );
    }

    [Fact]
    public void NegativeSizesMakeEmptyRectangles()
    {
        Assert.True(Rect.FromCenterSize(Vector2.Zero, new Vector2(1f, -1f)).IsEmpty);
        Assert.True(Rect.FromCenterHalfExtents(Vector2.Zero, new Vector2(-1f, 1f)).IsEmpty);
        Assert.True(Rect.FromMinMax(Vector2.One, Vector2.Zero).IsEmpty);
    }

    [Fact]
    public void RejectsInvalidInputs()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => Rect.FromMinMax(new Vector2(float.NaN, 0f), Vector2.One));
        Assert.Throws<ArgumentOutOfRangeException>(() => Rect.FromCenterSize(Vector2.Zero, new Vector2(1f, float.NaN)));
        Assert.Throws<ArgumentOutOfRangeException>(() => new Rect(0f, float.NaN, 1f, 1f));
        Assert.Throws<ArgumentOutOfRangeException>(() => new Rect(0f, 0f, float.PositiveInfinity, 1f));
        Assert.Throws<ArgumentOutOfRangeException>(() => Rect.Zero.Contains(new Vector2(float.PositiveInfinity, 0f)));
        Assert.Throws<ArgumentOutOfRangeException>(() => Rect.Zero.IntersectsCircle(Vector2.Zero, -0.1f));
        Assert.Throws<InvalidOperationException>(() => new Rect(0f, 0f, -1f, 1f).ClosestPoint(Vector2.Zero));
    }
}
