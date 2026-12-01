using System.Numerics;
using Acacia.Engine.Mathematics;
using Xunit;
using Plane = Acacia.Engine.Mathematics.Plane;

namespace Acacia.Engine.Tests;

public class PlaneFrustumTests
{
    [Fact]
    public void Plane_SignedDistanceMatchesNormalHalfSpaceConvention()
    {
        var plane = Plane.FromNormalAndPoint(new Vector3(0f, 2f, 0f), new Vector3(10f, 3f, -5f)).Normalized();
        Assert.Equal(Vector3.UnitY, plane.Normal);
        Assert.Equal(3f, plane.D, 5);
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
}
