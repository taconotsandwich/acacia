using System.Numerics;
using Acacia.Engine.Mathematics;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class Ray2DTests
{
    private static float? Hit(bool hit, float distance) => hit ? distance : null;

    [Theory]
    [InlineData(1e-30f)]
    [InlineData(40f)]
    [InlineData(1e30f)]
    public void Constructor_NormalizesTheDirection(float length) =>
        Assert.Equal(-Vector2.UnitY, new Ray2D(Vector2.One, new Vector2(0f, -length)).Direction);

    [Fact]
    public void Constructor_RefusesADirectionThatIsZeroOrNotFinite()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => new Ray2D(Vector2.Zero, Vector2.Zero));
        Assert.Throws<ArgumentOutOfRangeException>(() => new Ray2D(Vector2.Zero, new Vector2(float.NaN, 1f)));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            new Ray2D(new Vector2(0f, float.PositiveInfinity), Vector2.UnitX)
        );
    }

    [Fact]
    public void GetPointAndClosestPoint()
    {
        var ray = new Ray2D(new Vector2(1f, 2f), new Vector2(0f, -2f));
        Assert.Equal(new Vector2(1f, 2f), ray.Origin);
        Assert.Equal(new Vector2(0f, -1f), ray.Direction);
        Assert.Equal(new Vector2(1f, 0.5f), ray.GetPoint(1.5f));
        Assert.Equal(new Vector2(1f, -3f), ray.ClosestPoint(new Vector2(4f, -3f)));
        Assert.Equal(ray.Origin, ray.ClosestPoint(new Vector2(4f, 5f)));
        Assert.True(ray == new Ray2D(new Vector2(1f, 2f), new Vector2(0f, -2f)));
        Assert.True(ray != new Ray2D(Vector2.Zero, new Vector2(0f, -2f)));
    }

    [Fact]
    public void TryIntersectRect_EntersOnTheLaterAxis()
    {
        var rect = new Rect(-1f, -1f, 2f, 2f);
        float? Box(Ray2D ray) => Hit(ray.TryIntersectRect(rect, out float d), d);
        Assert.Equal(4f, Box(new Ray2D(new Vector2(-5f, 0f), new Vector2(2f, 0f))));
        var late = new Ray2D(new Vector2(-3f, -1.75f), new Vector2(1f, 0.25f));
        Assert.Equal(0f, Vector2.Distance(new Vector2(0f, -1f), late.GetPoint(Box(late)!.Value)), 5);
        Assert.Null(Box(new Ray2D(new Vector2(-5f, 0f), Vector2.UnitY)));
        Assert.Null(Box(new Ray2D(new Vector2(-5f, 2f), Vector2.UnitX)));
        Assert.Null(Box(new Ray2D(new Vector2(5f, 0f), Vector2.UnitX)));
        Assert.Null(Box(new Ray2D(new Vector2(-3f, 0f), new Vector2(1f, 1f))));
        Assert.Equal(0f, Box(new Ray2D(Vector2.Zero, Vector2.UnitX)));
    }

    [Fact]
    public void TryIntersectCircle_EntersAtTheNearEdge()
    {
        var circle = new Circle(new Vector2(10f, 0f), 2f);
        float? Round(Ray2D ray) => Hit(ray.TryIntersectCircle(circle, out float d), d);
        Assert.Equal(8f, Round(new Ray2D(Vector2.Zero, Vector2.UnitX)));
        Assert.Equal(8f, Round(new Ray2D(Vector2.Zero, new Vector2(4f, 0f))));
        Assert.Equal(0f, Round(new Ray2D(new Vector2(9f, 0f), Vector2.UnitY)));
        Assert.Null(Round(new Ray2D(Vector2.Zero, -Vector2.UnitX)));
        Assert.Null(Round(new Ray2D(new Vector2(0f, 3f), Vector2.UnitX)));
        Assert.Equal(10f, Round(new Ray2D(new Vector2(0f, 2f), Vector2.UnitX)));
    }

    [Fact]
    public void TryIntersectSegment_HitsWithinBothSpans()
    {
        var ray = new Ray2D(Vector2.Zero, new Vector2(2f, 0f));
        float? Edge(Vector2 start, Vector2 end) => Hit(ray.TryIntersectSegment(start, end, out float d), d);
        Assert.Equal(4f, Edge(new Vector2(4f, -1f), new Vector2(4f, 3f)));
        Assert.Equal(4f, Edge(new Vector2(4f, 3f), new Vector2(4f, -1f)));
        Assert.Null(Edge(new Vector2(4f, 1f), new Vector2(4f, 3f)));
        Assert.Null(Edge(new Vector2(4f, -3f), new Vector2(4f, -1f)));
        Assert.Null(Edge(new Vector2(-4f, -1f), new Vector2(-4f, 3f)));
        Assert.Null(Edge(new Vector2(1f, 0f), new Vector2(3f, 0f)));
        Assert.Equal(4f, Edge(new Vector2(4f, 0f), new Vector2(4f, 3f)));
    }
}
