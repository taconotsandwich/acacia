using System.Numerics;
using Acacia.Engine.Mathematics;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class GeometryTests
{
    private static readonly Vector2[] Square = [Vector2.Zero, new(2f, 0f), new(2f, 2f), new(0f, 2f)];

    [Fact]
    public void ClosestPointOnSegment_ClampsToItsEnds()
    {
        var (start, end) = (Vector2.Zero, new Vector2(4f, 0f));
        Assert.Equal(new Vector2(1f, 0f), Geometry2D.ClosestPointOnSegment(start, end, new Vector2(1f, 3f)));
        Assert.Equal(start, Geometry2D.ClosestPointOnSegment(start, end, new Vector2(-2f, 1f)));
        Assert.Equal(end, Geometry2D.ClosestPointOnSegment(start, end, new Vector2(9f, 1f)));
        Assert.Equal(end, Geometry2D.ClosestPointOnSegment(end, end, Vector2.Zero));
        var (start3, end3) = (Vector3.Zero, new Vector3(0f, 0f, 4f));
        Assert.Equal(new Vector3(0f, 0f, 3f), Geometry3D.ClosestPointOnSegment(start3, end3, new Vector3(1f, 1f, 3f)));
        Assert.Equal(start3, Geometry3D.ClosestPointOnSegment(start3, end3, new Vector3(0f, 1f, -3f)));
        Assert.Equal(end3, Geometry3D.ClosestPointOnSegment(start3, end3, new Vector3(0f, 1f, 7f)));
        Assert.Equal(start3, Geometry3D.ClosestPointOnSegment(start3, start3, Vector3.One));
    }

    [Fact]
    public void SignedAreaAndWinding_FollowTheVertexOrder()
    {
        Assert.Equal(4f, Geometry2D.PolygonSignedArea(Square));
        Assert.False(Geometry2D.IsPolygonClockwise(Square));
        Vector2[] clockwise = Square.Reverse().ToArray();
        Assert.Equal(-4f, Geometry2D.PolygonSignedArea(clockwise));
        Assert.True(Geometry2D.IsPolygonClockwise(clockwise));
        Assert.Equal(0f, Geometry2D.PolygonSignedArea([]));
        Assert.False(Geometry2D.IsPolygonClockwise([]));
    }

    [Fact]
    public void PolygonContainsPoint_UsesTheEvenOddRule()
    {
        Assert.True(Geometry2D.PolygonContainsPoint(Square, new Vector2(1f, 1f)));
        Assert.False(Geometry2D.PolygonContainsPoint(Square, new Vector2(3f, 1f)));
        Assert.False(Geometry2D.PolygonContainsPoint(Square, new Vector2(-1f, 1f)));
        Assert.False(Geometry2D.PolygonContainsPoint(Square, new Vector2(1f, 3f)));
        Assert.False(Geometry2D.PolygonContainsPoint([], Vector2.Zero));
        Vector2[] notched = [Vector2.Zero, new(4f, 0f), new(4f, 4f), new(2f, 1f), new(0f, 4f)];
        Assert.True(Geometry2D.PolygonContainsPoint(notched, new Vector2(1f, 1f)));
        Assert.True(Geometry2D.PolygonContainsPoint(notched, new Vector2(3.5f, 3f)));
        Assert.False(Geometry2D.PolygonContainsPoint(notched, new Vector2(2f, 3f)));
        Vector2[] bowTie = [Vector2.Zero, new(2f, 2f), new(2f, 0f), new(0f, 2f)];
        Assert.True(Geometry2D.PolygonContainsPoint(bowTie, new Vector2(0.2f, 0.9f)));
        Assert.False(Geometry2D.PolygonContainsPoint(bowTie, new Vector2(1f, 0.5f)));
    }

    [Fact]
    public void ConvexHull_DropsInteriorAndCollinearPoints()
    {
        Vector2[] points =
        [
            new(1f, 1f),
            new(2f, 2f),
            new(0f, 2f),
            new(1f, 0f),
            Vector2.Zero,
            new(2f, 0f),
            new(0f, 1f),
            new(2f, 2f),
        ];
        Assert.Equal(Square, Geometry2D.ConvexHull(points));
        Vector2[] hull = Geometry2D.ConvexHull([new Vector2(3f, 1f), Vector2.Zero, new Vector2(1f, 3f)]);
        Assert.Equal([Vector2.Zero, new Vector2(3f, 1f), new Vector2(1f, 3f)], hull);
        Assert.False(Geometry2D.IsPolygonClockwise(hull));
        Assert.Empty(Geometry2D.ConvexHull([]));
        Assert.Equal([Vector2.One], Geometry2D.ConvexHull([Vector2.One, Vector2.One]));
        Assert.Equal([Vector2.Zero, Vector2.UnitX], Geometry2D.ConvexHull([Vector2.UnitX, Vector2.Zero]));
        Assert.Equal(
            [Vector2.Zero, new Vector2(2f, 2f)],
            Geometry2D.ConvexHull([Vector2.Zero, new Vector2(2f, 2f), Vector2.One])
        );
    }

    [Fact]
    public void ClosestPointsBetweenSegments_CrossingSkewAndClamped()
    {
        Assert.Equal(
            (Vector3.Zero, new Vector3(0f, 0f, 2f)),
            Geometry3D.ClosestPointsBetweenSegments(
                new(-1f, 0f, 0f),
                new(1f, 0f, 0f),
                new(0f, -1f, 2f),
                new(0f, 1f, 2f)
            )
        );
        Assert.Equal(
            (new Vector3(1f, 0f, 0f), new Vector3(3f, 0f, 1f)),
            Geometry3D.ClosestPointsBetweenSegments(Vector3.Zero, new(1f, 0f, 0f), new(3f, -1f, 1f), new(3f, 1f, 1f))
        );
        Assert.Equal(
            (Vector3.Zero, new Vector3(0f, 2f, 1f)),
            Geometry3D.ClosestPointsBetweenSegments(new(-1f, 0f, 0f), new(1f, 0f, 0f), new(0f, 2f, 1f), new(0f, 5f, 1f))
        );
        Assert.Equal(
            (new Vector3(0.5f, 0f, 0f), new Vector3(0.5f, -2f, 1f)),
            Geometry3D.ClosestPointsBetweenSegments(
                new(-1f, 0f, 0f),
                new(1f, 0f, 0f),
                new(0.5f, -5f, 1f),
                new(0.5f, -2f, 1f)
            )
        );
    }

    [Fact]
    public void ClosestPointsBetweenSegments_ParallelAndDegenerate()
    {
        var (first, second) = Geometry3D.ClosestPointsBetweenSegments(
            Vector3.Zero,
            new(4f, 0f, 0f),
            new(1f, 2f, 0f),
            new(3f, 2f, 0f)
        );
        Assert.Equal(2f, (second - first).Length());
        var point = new Vector3(1f, 1f, 1f);
        Assert.Equal(
            (point, new Vector3(0f, 0f, 1f)),
            Geometry3D.ClosestPointsBetweenSegments(point, point, Vector3.Zero, new(0f, 0f, 4f))
        );
        Assert.Equal(
            (new Vector3(0f, 0f, 1f), point),
            Geometry3D.ClosestPointsBetweenSegments(Vector3.Zero, new(0f, 0f, 4f), point, point)
        );
        Assert.Equal(
            (point, Vector3.Zero),
            Geometry3D.ClosestPointsBetweenSegments(point, point, Vector3.Zero, Vector3.Zero)
        );
    }
}
