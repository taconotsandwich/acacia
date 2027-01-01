using System.Numerics;
using Acacia.Engine.Mathematics;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class ShapeTests
{
    private static OrientedBox Turned() =>
        new(
            new Vector3(0f, 0f, 10f),
            new Vector3(2f, 0.5f, 0.5f),
            Quaternion.CreateFromAxisAngle(Vector3.UnitY, MathF.PI / 2f)
        );

    private static void AssertNear(Vector3 expected, Vector3 actual) =>
        Assert.True(Vector3.Distance(expected, actual) < 1e-5f, $"expected {expected}, got {actual}");

    [Fact]
    public void Sphere_ContainsAndClosestPoint()
    {
        var sphere = new Sphere(new Vector3(1f, 0f, 0f), 2f);
        Assert.Equal(new Vector3(1f, 0f, 0f), sphere.Center);
        Assert.Equal(2f, sphere.Radius);
        Assert.True(sphere.ContainsPoint(new Vector3(1f, 1f, 1f)));
        Assert.True(sphere.ContainsPoint(new Vector3(3f, 0f, 0f)));
        Assert.False(sphere.ContainsPoint(new Vector3(3.1f, 0f, 0f)));
        Assert.Equal(new Vector3(1f, 0f, 2f), sphere.ClosestPoint(new Vector3(1f, 0f, 10f)));
        Assert.Equal(new Vector3(1.5f, 0.5f, 0f), sphere.ClosestPoint(new Vector3(1.5f, 0.5f, 0f)));
        Assert.True(sphere == new Sphere(new Vector3(1f, 0f, 0f), 2f));
        Assert.True(sphere != new Sphere(Vector3.Zero, 2f));
    }

    [Fact]
    public void Circle_ContainsAndClosestPoint()
    {
        var circle = new Circle(new Vector2(0f, 1f), 2f);
        Assert.Equal(new Vector2(0f, 1f), circle.Center);
        Assert.Equal(2f, circle.Radius);
        Assert.True(circle.ContainsPoint(new Vector2(1f, 2f)));
        Assert.True(circle.ContainsPoint(new Vector2(0f, 3f)));
        Assert.False(circle.ContainsPoint(new Vector2(0f, 3.1f)));
        Assert.Equal(new Vector2(2f, 1f), circle.ClosestPoint(new Vector2(10f, 1f)));
        Assert.Equal(new Vector2(0.5f, 0.5f), circle.ClosestPoint(new Vector2(0.5f, 0.5f)));
        Assert.True(circle == new Circle(new Vector2(0f, 1f), 2f));
    }

    [Fact]
    public void Capsule_CoversTheCylinderAndBothCaps()
    {
        var capsule = new Capsule(Vector3.Zero, new Vector3(0f, 4f, 0f), 1f);
        Assert.Equal(Vector3.Zero, capsule.Start);
        Assert.Equal(new Vector3(0f, 4f, 0f), capsule.End);
        Assert.Equal(1f, capsule.Radius);
        Assert.True(capsule.ContainsPoint(new Vector3(1f, 2f, 0f)));
        Assert.True(capsule.ContainsPoint(new Vector3(0f, 5f, 0f)));
        Assert.True(capsule.ContainsPoint(new Vector3(0f, -1f, 0f)));
        Assert.False(capsule.ContainsPoint(new Vector3(0f, 5.1f, 0f)));
        Assert.False(capsule.ContainsPoint(new Vector3(0.8f, -0.8f, 0f)));
        Assert.False(capsule.ContainsPoint(new Vector3(1.1f, 2f, 0f)));
        Assert.Equal(new Vector3(1f, 2f, 0f), capsule.ClosestPoint(new Vector3(5f, 2f, 0f)));
        Assert.Equal(new Vector3(0f, 5f, 0f), capsule.ClosestPoint(new Vector3(0f, 9f, 0f)));
        Assert.Equal(new Vector3(0f, 0f, -1f), capsule.ClosestPoint(new Vector3(0f, 0f, -3f)));
        Assert.Equal(new Vector3(0.5f, 3f, 0f), capsule.ClosestPoint(new Vector3(0.5f, 3f, 0f)));
    }

    [Theory]
    [InlineData(float.NaN)]
    [InlineData(float.PositiveInfinity)]
    [InlineData(-0.5f)]
    public void RoundShapes_RefuseARadiusThatIsNoSize(float radius)
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => new Sphere(Vector3.Zero, radius));
        Assert.Throws<ArgumentOutOfRangeException>(() => new Circle(Vector2.Zero, radius));
        Assert.Throws<ArgumentOutOfRangeException>(() => new Capsule(Vector3.Zero, Vector3.UnitY, radius));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            new OrientedBox(Vector3.Zero, new Vector3(1f, radius, 1f), Quaternion.Identity)
        );
    }

    [Theory]
    [InlineData(float.NaN)]
    [InlineData(float.NegativeInfinity)]
    public void Shapes_RefuseAPositionThatIsNotFinite(float number)
    {
        var broken = new Vector3(0f, number, 0f);
        Assert.Throws<ArgumentOutOfRangeException>(() => new Sphere(broken, 1f));
        Assert.Throws<ArgumentOutOfRangeException>(() => new Circle(new Vector2(0f, number), 1f));
        Assert.Throws<ArgumentOutOfRangeException>(() => new Capsule(broken, Vector3.Zero, 1f));
        Assert.Throws<ArgumentOutOfRangeException>(() => new Capsule(Vector3.Zero, broken, 1f));
        Assert.Throws<ArgumentOutOfRangeException>(() => new OrientedBox(broken, Vector3.One, Quaternion.Identity));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            new OrientedBox(Vector3.Zero, Vector3.One, new Quaternion(number, 0f, 0f, 1f))
        );
    }

    [Fact]
    public void Shapes_TakeASizeOfZero()
    {
        Assert.Equal(0f, new Sphere(Vector3.One, 0f).Radius);
        Assert.Equal(0f, new Circle(Vector2.One, 0f).Radius);
        Assert.Equal(0f, new Capsule(Vector3.Zero, Vector3.One, 0f).Radius);
        Assert.Equal(Vector3.Zero, new OrientedBox(Vector3.One, Vector3.Zero, Quaternion.Identity).HalfExtents);
    }

    [Fact]
    public void OrientedBox_FollowsItsRotation()
    {
        OrientedBox box = Turned();
        Assert.True(box.ContainsPoint(new Vector3(0f, 0f, 11.5f)));
        Assert.True(box.ContainsPoint(new Vector3(0.4f, 0.4f, 8.5f)));
        Assert.False(box.ContainsPoint(new Vector3(1.5f, 0f, 10f)));
        Assert.False(box.ContainsPoint(new Vector3(0f, 0.6f, 10f)));
        Assert.False(box.ContainsPoint(new Vector3(0f, 0f, 12.5f)));
        AssertNear(new Vector3(0.5f, 0f, 12f), box.ClosestPoint(new Vector3(3f, 0f, 14f)));
        var inside = new Vector3(0.1f, -0.2f, 9f);
        AssertNear(inside, box.ClosestPoint(inside));
    }

    [Fact]
    public void OrientedBox_CornersSpanEverySignCombination()
    {
        var axisAligned = new OrientedBox(new Vector3(1f, 2f, 3f), new Vector3(1f, 2f, 3f), Quaternion.Identity);
        Vector3[] corners = axisAligned.Corners();
        Assert.Equal(Vector3.Zero, corners[0]);
        Assert.Equal(new Vector3(2f, 0f, 0f), corners[1]);
        Assert.Equal(new Vector3(0f, 4f, 0f), corners[2]);
        Assert.Equal(new Vector3(0f, 0f, 6f), corners[4]);
        Assert.Equal(new Vector3(2f, 4f, 6f), corners[7]);
        foreach (Vector3 corner in Turned().Corners())
        {
            Assert.True(MathF.Abs(corner.Z - 10f) > 1.9f, $"{corner}");
            Assert.True(MathF.Abs(MathF.Abs(corner.X) - 0.5f) < 1e-5f, $"{corner}");
        }
    }

    [Fact]
    public void Triangle_NormalAreaAndWinding()
    {
        var triangle = new Triangle(Vector3.Zero, new Vector3(4f, 0f, 0f), new Vector3(0f, 4f, 0f));
        Assert.Equal(Vector3.UnitZ, triangle.Normal);
        Assert.Equal(-Vector3.UnitZ, new Triangle(triangle.A, triangle.C, triangle.B).Normal);
        Assert.Equal(8f, triangle.Area);
        var line = new Triangle(Vector3.Zero, Vector3.UnitX, new Vector3(2f, 0f, 0f));
        Assert.Equal(Vector3.Zero, line.Normal);
        Assert.Equal(0f, line.Area);
    }

    [Fact]
    public void Triangle_ClosestPointFindsEveryRegion()
    {
        var triangle = new Triangle(Vector3.Zero, new Vector3(4f, 0f, 0f), new Vector3(0f, 4f, 0f));
        (Vector3 Point, Vector3 Expected)[] cases =
        [
            (new Vector3(1f, 1f, 3f), new Vector3(1f, 1f, 0f)),
            (new Vector3(-1f, -1f, 0f), triangle.A),
            (new Vector3(6f, -1f, 0f), triangle.B),
            (new Vector3(-1f, 6f, 0f), triangle.C),
            (new Vector3(2f, -3f, 1f), new Vector3(2f, 0f, 0f)),
            (new Vector3(-3f, 2f, 1f), new Vector3(0f, 2f, 0f)),
            (new Vector3(3f, 3f, 0f), new Vector3(2f, 2f, 0f)),
        ];
        foreach ((Vector3 point, Vector3 expected) in cases)
            Assert.Equal(expected, triangle.ClosestPoint(point));
        var line = new Triangle(Vector3.Zero, new Vector3(2f, 0f, 0f), new Vector3(4f, 0f, 0f));
        Vector3 closest = line.ClosestPoint(new Vector3(3f, 1f, 0f));
        Assert.Equal(0f, closest.Y);
        Assert.InRange(closest.X, 0f, 4f);
        Assert.Equal(Vector3.One, new Triangle(Vector3.One, Vector3.One, Vector3.One).ClosestPoint(Vector3.Zero));
    }
}
