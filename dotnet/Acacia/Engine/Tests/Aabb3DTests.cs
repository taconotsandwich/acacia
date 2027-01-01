using System.Numerics;
using System.Runtime.InteropServices;
using Acacia.Engine.Mathematics;
using Xunit;

namespace Acacia.Engine.Tests;

public class Aabb3DTests
{
    [Fact]
    public void Aabb3D_HasExpectedLayoutAndHelpers()
    {
        Assert.Equal(24, Marshal.SizeOf<Aabb3D>());

        var box = Aabb3D.FromCenterSize(new Vector3(1f, 2f, 3f), new Vector3(2f, 4f, 6f));
        Assert.Equal(new Vector3(0f, 0f, 0f), box.Min);
        Assert.Equal(new Vector3(2f, 4f, 6f), box.Max);
        Assert.Equal(new Vector3(1f, 2f, 3f), box.Center);
        Assert.Equal(new Vector3(2f, 4f, 6f), box.Size);
        Assert.Equal(new Vector3(1f, 2f, 3f), box.HalfExtents);
        Assert.Equal(48f, box.Volume);
        Assert.Equal(88f, box.SurfaceArea);
        Assert.False(box.IsEmpty);
        Assert.Equal(8, box.Corners().Length);
        Assert.Contains(new Vector3(0f, 0f, 0f), box.Corners());
        Assert.Contains(new Vector3(2f, 4f, 6f), box.Corners());
    }

    [Fact]
    public void Aabb3D_IsEmptyWhenInvertedAndRefusesNumbersThatAreNotFinite()
    {
        Assert.True(new Aabb3D(Vector3.One, Vector3.Zero).IsEmpty);
        Assert.True(Aabb3D.FromCenterSize(Vector3.Zero, new Vector3(1f, -1f, 1f)).IsEmpty);
        Assert.Throws<ArgumentOutOfRangeException>(() => new Aabb3D(Vector3.Zero, new Vector3(float.NaN)));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            Aabb3D.FromCenterHalfExtents(Vector3.Zero, new Vector3(0f, float.PositiveInfinity, 0f))
        );
    }

    [Fact]
    public void Aabb3D_QueriesAndEmptyIdentityWork()
    {
        var box = Aabb3D.FromMinMax(Vector3.Zero, Vector3.One);
        Assert.True(box.IntersectsSphere(new Vector3(1.5f, 0.5f, 0.5f), 0.5f));
        Assert.False(box.IntersectsSphere(new Vector3(2f, 0.5f, 0.5f), 0.5f));
        Assert.Equal(new Vector3(1f, 0.5f, 0.5f), box.ClosestPoint(new Vector3(4f, 0.5f, 0.5f)));

        var expanded = Aabb3D.Empty.Union(box).MergedWithPoint(new Vector3(-2f, 3f, 4f));
        Assert.Equal(new Vector3(-2f, 0f, 0f), expanded.Min);
        Assert.Equal(new Vector3(1f, 3f, 4f), expanded.Max);

        Assert.True(Aabb3D.Empty.IsEmpty);
        Assert.Equal(0f, Aabb3D.Empty.Volume);
        Assert.Equal(0f, Aabb3D.Empty.SurfaceArea);
        Assert.False(Aabb3D.Empty.ContainsPoint(Vector3.Zero));
        Assert.False(Aabb3D.Empty.Intersects(box));
        Assert.False(Aabb3D.Empty.IntersectsSphere(Vector3.Zero, 10f));
    }
}
