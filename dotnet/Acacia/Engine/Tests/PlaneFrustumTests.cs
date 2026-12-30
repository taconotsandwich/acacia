using System.Numerics;
using Acacia.Engine.Mathematics;
using Xunit;

namespace Acacia.Engine.Tests;

public class PlaneFrustumTests
{
    [Fact]
    public void Plane_SignedDistanceMatchesNormalHalfSpaceConvention()
    {
        var plane = Plane.Normalize(Plane.FromNormalAndPoint(new Vector3(0f, 2f, 0f), new Vector3(10f, 3f, -5f)));
        Assert.Equal(Vector3.UnitY, plane.Normal);
        Assert.Equal(-3f, plane.D, 5);
        Assert.Equal(0f, plane.SignedDistance(new Vector3(0f, 3f, 0f)), 5);
        Assert.Equal(2f, plane.SignedDistance(new Vector3(0f, 5f, 0f)), 5);
        Assert.Equal(-4f, plane.SignedDistance(new Vector3(0f, -1f, 0f)), 5);
    }

    [Fact]
    public void Frustum_FromViewProj_CulledAndContainedShapes()
    {
        var view = Matrix4x4.CreateLookAt(Vector3.Zero, -Vector3.UnitZ, Vector3.UnitY);
        var proj = Matrix4x4.CreatePerspectiveFieldOfView(MathF.PI / 2f, 1f, 1f, 10f);
        var frustum = Frustum.FromViewProj(view * proj);

        Assert.True(frustum.ContainsSphere(new Vector3(0f, 0f, -5f), 0.5f));
        Assert.False(frustum.ContainsSphere(new Vector3(0f, 0f, 2f), 0.5f));
        Assert.False(frustum.ContainsSphere(new Vector3(0f, 0f, -12f), 0.5f));
        Assert.False(frustum.ContainsSphere(new Vector3(20f, 0f, -5f), 0.5f));

        Assert.True(frustum.IntersectsAabb(Aabb3D.FromCenterSize(new Vector3(0f, 0f, -5f), Vector3.One)));
        Assert.False(frustum.IntersectsAabb(Aabb3D.FromCenterSize(new Vector3(0f, 0f, -15f), Vector3.One)));
        Assert.False(frustum.IntersectsAabb(Aabb3D.Empty));
    }

    [Fact]
    public void Frustum_FromViewProj_NearAndFarPlanesMatchZeroToOneDepth_Perspective()
    {
        var view = Matrix4x4.CreateLookAt(Vector3.Zero, -Vector3.UnitZ, Vector3.UnitY);
        var proj = Matrix4x4.CreatePerspectiveFieldOfView(MathF.PI / 2f, 1f, 1f, 10f);
        var frustum = Frustum.FromViewProj(view * proj);

        Assert.Equal(0f, frustum.Near.SignedDistance(new Vector3(0f, 0f, -1f)), 5);
        Assert.Equal(0f, frustum.Far.SignedDistance(new Vector3(0f, 0f, -10f)), 5);

        Assert.False(frustum.ContainsSphere(new Vector3(0f, 0f, -0.5f), 0.1f));
        Assert.False(frustum.ContainsSphere(new Vector3(0f, 0f, -0.75f), 0.1f));
        Assert.True(frustum.ContainsSphere(new Vector3(0f, 0f, -1.1f), 0.05f));
        Assert.True(frustum.ContainsSphere(new Vector3(0f, 0f, -9.9f), 0.05f));
        Assert.False(frustum.ContainsSphere(new Vector3(0f, 0f, -10.2f), 0.1f));

        Assert.False(
            frustum.IntersectsAabb(Aabb3D.FromMinMax(new Vector3(-0.2f, -0.2f, -0.8f), new Vector3(0.2f, 0.2f, -0.4f)))
        );
        Assert.True(
            frustum.IntersectsAabb(Aabb3D.FromMinMax(new Vector3(-0.2f, -0.2f, -1.2f), new Vector3(0.2f, 0.2f, -0.8f)))
        );
    }

    [Fact]
    public void Frustum_FromViewProj_NearAndFarPlanesMatchZeroToOneDepth_Orthographic()
    {
        var view = Matrix4x4.CreateLookAt(Vector3.Zero, -Vector3.UnitZ, Vector3.UnitY);
        var proj = Matrix4x4.CreateOrthographic(4f, 4f, 1f, 10f);
        var frustum = Frustum.FromViewProj(view * proj);

        Assert.Equal(0f, frustum.Near.SignedDistance(new Vector3(0f, 0f, -1f)), 5);
        Assert.Equal(0f, frustum.Far.SignedDistance(new Vector3(0f, 0f, -10f)), 5);

        Assert.False(frustum.ContainsSphere(new Vector3(0f, 0f, -0.5f), 0.1f));
        Assert.True(frustum.ContainsSphere(new Vector3(0f, 0f, -1.1f), 0.05f));
        Assert.True(frustum.ContainsSphere(new Vector3(0f, 0f, -9.9f), 0.05f));
        Assert.False(frustum.ContainsSphere(new Vector3(0f, 0f, -10.2f), 0.1f));

        Assert.False(
            frustum.IntersectsAabb(Aabb3D.FromMinMax(new Vector3(-0.2f, -0.2f, -0.8f), new Vector3(0.2f, 0.2f, -0.4f)))
        );
        Assert.True(
            frustum.IntersectsAabb(Aabb3D.FromMinMax(new Vector3(-0.2f, -0.2f, -1.2f), new Vector3(0.2f, 0.2f, -0.8f)))
        );
    }
}
