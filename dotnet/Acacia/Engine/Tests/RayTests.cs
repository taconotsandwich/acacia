using System.Numerics;
using Acacia.Engine.Mathematics;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class RayTests
{
    private static readonly Aabb3D UnitBox = new(new Vector3(-1f), new Vector3(1f));

    [Theory]
    [InlineData(1e-30f)]
    [InlineData(0.5f)]
    [InlineData(40f)]
    [InlineData(1e30f)]
    public void Constructor_NormalizesTheDirection(float length)
    {
        var ray = new Ray(Vector3.One, new Vector3(0f, -length, 0f));
        Assert.Equal(-Vector3.UnitY, ray.Direction);
        Assert.Equal(new Vector3(1f, -1f, 1f), ray.GetPoint(2f));
    }

    [Fact]
    public void Constructor_RefusesADirectionThatIsZeroOrNotFinite()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => new Ray(Vector3.Zero, Vector3.Zero));
        Assert.Throws<ArgumentOutOfRangeException>(() => new Ray(Vector3.Zero, new Vector3(0f, float.NaN, 1f)));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            new Ray(new Vector3(float.PositiveInfinity, 0f, 0f), Vector3.UnitX)
        );
    }

    private static float? Hit(bool hit, float distance) => hit ? distance : null;

    private static float? Aabb(Ray ray) => Hit(ray.TryIntersectAabb(UnitBox, out float d), d);

    [Fact]
    public void ClosestPoint_ProjectsOntoTheRayAndStopsAtItsOrigin()
    {
        var ray = new Ray(new Vector3(1f, 0f, 0f), new Vector3(0f, 2f, 0f));
        Assert.Equal(new Vector3(1f, 3f, 0f), ray.ClosestPoint(new Vector3(5f, 3f, -2f)));
        Assert.Equal(ray.Origin, ray.ClosestPoint(new Vector3(5f, -3f, 0f)));
    }

    [Fact]
    public void TryIntersectAabb_ReportsTheDistanceToItsEntry()
    {
        Assert.Equal(4f, Aabb(new Ray(new Vector3(0f, 0f, -5f), new Vector3(0f, 0f, 2f))));
        Assert.Null(Aabb(new Ray(new Vector3(0f, 0f, -5f), Vector3.UnitX)));
        Assert.Null(Aabb(new Ray(new Vector3(0f, 0f, 5f), Vector3.UnitZ)));
        Assert.Equal(0f, Aabb(new Ray(new Vector3(0.5f, 0f, 0f), Vector3.UnitY)));
        Assert.Equal(4f, Aabb(new Ray(new Vector3(1f, 0f, -5f), Vector3.UnitZ)));
        Assert.Null(Aabb(new Ray(new Vector3(1.5f, 0f, -5f), Vector3.UnitZ)));
        Assert.Null(Aabb(new Ray(new Vector3(0f, -1.5f, -5f), Vector3.UnitZ)));
        Assert.Equal(2f * MathF.Sqrt(3f), Aabb(new Ray(new Vector3(-3f), Vector3.One))!.Value, 5);
        Assert.Null(Aabb(new Ray(new Vector3(-3f, 0f, 0f), new Vector3(1f, 1f, 0f))));
        var late = new Ray(new Vector3(-3f, -1.75f, 0f), new Vector3(1f, 0.25f, 0f));
        Assert.Equal(0f, Vector3.Distance(new Vector3(0f, -1f, 0f), late.GetPoint(Aabb(late)!.Value)), 5);
    }

    [Fact]
    public void TryIntersectOrientedBox_FollowsItsRotationAndCenter()
    {
        var turned = new OrientedBox(
            new Vector3(0f, 0f, 10f),
            new Vector3(2f, 0.5f, 0.5f),
            Quaternion.CreateFromAxisAngle(Vector3.UnitY, MathF.PI / 2f)
        );
        Assert.True(new Ray(Vector3.Zero, Vector3.UnitZ).TryIntersectOrientedBox(turned, out float distance));
        Assert.InRange(distance, 8f - 1e-5f, 8f + 1e-5f);
        Assert.False(new Ray(new Vector3(1f, 0f, 0f), Vector3.UnitZ).TryIntersectOrientedBox(turned, out _));
        Assert.True(new Ray(new Vector3(0f, 0f, 11.5f), Vector3.UnitX).TryIntersectOrientedBox(turned, out distance));
        Assert.Equal(0f, distance);
    }

    [Fact]
    public void TryIntersectPlane_HitsFromEitherSideAndIgnoresPlanesBehind()
    {
        var floor = new System.Numerics.Plane(Vector3.UnitY, -2f);
        float? Floor(Ray ray) => Hit(ray.TryIntersectPlane(floor, out float d), d);
        Assert.Equal(4f, Floor(new Ray(new Vector3(0f, 6f, 0f), new Vector3(0f, -2f, 0f))));
        Assert.Equal(4f, Floor(new Ray(new Vector3(3f, -2f, 1f), Vector3.UnitY)));
        Assert.Null(Floor(new Ray(new Vector3(0f, 6f, 0f), Vector3.UnitY)));
        Assert.Null(Floor(new Ray(new Vector3(0f, 6f, 0f), Vector3.UnitX)));
        Assert.Equal(0f, Floor(new Ray(new Vector3(0f, 2f, 0f), Vector3.UnitY)));
    }

    [Fact]
    public void TryIntersectSphere_EntersAtTheNearSurface()
    {
        var sphere = new Sphere(new Vector3(0f, 0f, 10f), 2f);
        float? Round(Ray ray) => Hit(ray.TryIntersectSphere(sphere, out float d), d);
        Assert.Equal(8f, Round(new Ray(Vector3.Zero, Vector3.UnitZ)));
        Assert.Equal(8f, Round(new Ray(Vector3.Zero, new Vector3(0f, 0f, 4f))));
        Assert.Equal(0f, Round(new Ray(new Vector3(0f, 0f, 9f), Vector3.UnitX)));
        Assert.Null(Round(new Ray(Vector3.Zero, -Vector3.UnitZ)));
        Assert.Null(Round(new Ray(new Vector3(3f, 0f, 0f), Vector3.UnitZ)));
        Assert.Equal(10f, Round(new Ray(new Vector3(2f, 0f, 0f), Vector3.UnitZ)));
    }

    [Fact]
    public void TryIntersectTriangle_HitsInsideFromBothSides()
    {
        var triangle = new Triangle(new Vector3(0f, 0f, 5f), new Vector3(4f, 0f, 5f), new Vector3(0f, 4f, 5f));
        float? Face(Ray ray) => Hit(ray.TryIntersectTriangle(triangle, out float d), d);
        Assert.Equal(5f, Face(new Ray(new Vector3(1f, 1f, 0f), Vector3.UnitZ)));
        Assert.Equal(4f, Face(new Ray(new Vector3(1f, 1f, 9f), new Vector3(0f, 0f, -2f))));
        Assert.Null(Face(new Ray(new Vector3(3f, 3f, 0f), Vector3.UnitZ)));
        Assert.Null(Face(new Ray(new Vector3(-0.5f, 1f, 0f), Vector3.UnitZ)));
        Assert.Null(Face(new Ray(new Vector3(1f, -0.5f, 0f), Vector3.UnitZ)));
        Assert.Null(Face(new Ray(new Vector3(1f, 1f, 6f), Vector3.UnitZ)));
        Assert.Null(Face(new Ray(new Vector3(1f, 1f, 5f), Vector3.UnitX)));
        Assert.Equal(5f, Face(new Ray(new Vector3(2f, 2f, 0f), Vector3.UnitZ)));
        Assert.Equal(5f, Face(new Ray(new Vector3(4f, 0f, 0f), Vector3.UnitZ)));
        var line = new Triangle(Vector3.Zero, Vector3.UnitX, new Vector3(2f, 0f, 0f));
        Assert.False(new Ray(new Vector3(0.5f, 0f, -1f), Vector3.UnitZ).TryIntersectTriangle(line, out _));
    }
}
