using System.Numerics;
using Acacia.Engine.Mathematics;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class Ray2DTests
{
    private static float? Hit(bool hit, float distance) => hit ? distance : null;

    [Fact]
    public void GetPointAndClosestPoint()
    {
        var ray = new Ray2D(new Vector2(1f, 2f), new Vector2(0f, -2f));
        Assert.Equal(new Vector2(1f, 2f), ray.Origin);
        Assert.Equal(new Vector2(0f, -2f), ray.Direction);
        Assert.Equal(new Vector2(1f, -1f), ray.GetPoint(1.5f));
        Assert.Equal(new Vector2(1f, -3f), ray.ClosestPoint(new Vector2(4f, -3f)));
        Assert.Equal(ray.Origin, ray.ClosestPoint(new Vector2(4f, 5f)));
        Assert.Equal(Vector2.One, new Ray2D(Vector2.One, Vector2.Zero).ClosestPoint(Vector2.Zero));
        Assert.True(ray == new Ray2D(new Vector2(1f, 2f), new Vector2(0f, -2f)));
        Assert.True(ray != new Ray2D(Vector2.Zero, new Vector2(0f, -2f)));
    }

    [Fact]
    public void TryIntersectRect_EntersOnTheLaterAxis()
    {
        var rect = new Rect(-1f, -1f, 2f, 2f);
        float? Box(Ray2D ray) => Hit(ray.TryIntersectRect(rect, out float d), d);
        Assert.Equal(2f, Box(new Ray2D(new Vector2(-5f, 0f), new Vector2(2f, 0f))));
        Assert.Equal(3f, Box(new Ray2D(new Vector2(-3f, -1.75f), new Vector2(1f, 0.25f))));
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
        Assert.Equal(2f, Round(new Ray2D(Vector2.Zero, new Vector2(4f, 0f))));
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
        Assert.Equal(2f, Edge(new Vector2(4f, -1f), new Vector2(4f, 3f)));
        Assert.Equal(2f, Edge(new Vector2(4f, 3f), new Vector2(4f, -1f)));
        Assert.Null(Edge(new Vector2(4f, 1f), new Vector2(4f, 3f)));
        Assert.Null(Edge(new Vector2(4f, -3f), new Vector2(4f, -1f)));
        Assert.Null(Edge(new Vector2(-4f, -1f), new Vector2(-4f, 3f)));
        Assert.Null(Edge(new Vector2(1f, 0f), new Vector2(3f, 0f)));
        Assert.Equal(2f, Edge(new Vector2(4f, 0f), new Vector2(4f, 3f)));
    }
}
