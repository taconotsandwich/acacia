using System.Numerics;
using System.Runtime.InteropServices;
using Acacia.Engine.Mathematics;
using Xunit;

namespace Acacia.Engine.Tests;

public class Aabb2DTests
{
    [Fact]
    public void Aabb2D_HasExpectedLayoutAndHelpers()
    {
        Assert.Equal(16, Marshal.SizeOf<Aabb2D>());

        var box = Aabb2D.FromCenterSize(new Vector2(2f, 3f), new Vector2(4f, 6f));
        Assert.Equal(new Vector2(0f, 0f), box.Min);
        Assert.Equal(new Vector2(4f, 6f), box.Max);
        Assert.Equal(new Vector2(2f, 3f), box.Center);
        Assert.Equal(new Vector2(4f, 6f), box.Size);
        Assert.Equal(new Vector2(2f, 3f), box.HalfExtents);
        Assert.Equal(4f, box.Width);
        Assert.Equal(6f, box.Height);
        Assert.Equal(24f, box.Area);
        Assert.False(box.IsEmpty);
        Assert.Equal(new Rect(0f, 0f, 4f, 6f), box.ToRect());
        Assert.Equal(box, Aabb2D.FromRect(new Rect(0f, 0f, 4f, 6f)));
    }

    [Fact]
    public void Aabb2D_QueriesAndOperationsMatchExpectations()
    {
        var a = Aabb2D.FromMinMax(Vector2.Zero, new Vector2(2f, 2f));
        var b = Aabb2D.FromMinMax(new Vector2(2f, 1f), new Vector2(4f, 3f));

        Assert.True(a.ContainsPoint(new Vector2(2f, 2f)));
        Assert.False(a.ContainsHalfOpen(new Vector2(2f, 1f)));
        Assert.True(a.ContainsHalfOpen(new Vector2(0f, 0f)));

        Assert.True(a.Intersects(b));
        Assert.False(a.IntersectsOpen(b));
        Assert.True(a.IntersectsCircle(new Vector2(3f, 1f), 1f));
        Assert.False(a.IntersectsCircle(new Vector2(3.5f, 1f), 1f));
        Assert.Equal(new Vector2(2f, 1f), a.ClosestPoint(new Vector2(5f, 1f)));

        var merged = Aabb2D.Empty.Union(a).MergedWithPoint(new Vector2(-1f, 3f));
        Assert.Equal(new Vector2(-1f, 0f), merged.Min);
        Assert.Equal(new Vector2(2f, 3f), merged.Max);
        Assert.True(Aabb2D.Empty.IsEmpty);
        Assert.Equal(0f, Aabb2D.Empty.Area);
    }

    [Fact]
    public void Aabb2D_RejectsInvalidInputs()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => Aabb2D.FromMinMax(new Vector2(float.NaN, 0f), Vector2.One));
        Assert.Throws<ArgumentException>(() => Aabb2D.FromMinMax(new Vector2(2f, 0f), Vector2.One));
        Assert.Throws<ArgumentOutOfRangeException>(() => Aabb2D.FromCenterSize(Vector2.Zero, new Vector2(1f, -1f)));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            Aabb2D.FromCenterHalfExtents(Vector2.Zero, new Vector2(-1f, 1f))
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            Aabb2D.Zero.ContainsPoint(new Vector2(float.PositiveInfinity, 0f))
        );
        Assert.Throws<ArgumentOutOfRangeException>(() => Aabb2D.Zero.IntersectsCircle(Vector2.Zero, -0.1f));
        Assert.Throws<InvalidOperationException>(() => Aabb2D.Empty.ClosestPoint(Vector2.Zero));
    }
}
