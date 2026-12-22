using System.Numerics;
using Acacia.Engine.Cameras3D;
using Acacia.Engine.Rendering3D;
using Xunit;

namespace Acacia.Engine.Tests.Cinemachine;

public class CameraStateTests
{
    private static CameraState3D SampleA() =>
        new CameraState3D
        {
            Position = new Vector3(0f, 0f, 0f),
            Rotation = Quaternion.Identity,
            FieldOfView = 30f,
            NearClip = 0.1f,
            FarClip = 500f,
            Dutch = 0f,
            Lens = new CameraLens(24f, 1.5f, 2f, 5, 0f),
        };

    private static CameraState3D SampleB() =>
        new CameraState3D
        {
            Position = new Vector3(10f, 20f, -30f),
            Rotation = Quaternion.CreateFromAxisAngle(Vector3.UnitY, MathF.PI / 2f), // 90 deg yaw
            FieldOfView = 90f,
            NearClip = 0.3f,
            FarClip = 1500f,
            Dutch = 40f,
            Lens = new CameraLens(36f, 5.5f, 12f, 9, 30f),
        };

    [Fact]
    public void Lerp_AtZero_ReturnsA()
    {
        var a = SampleA();
        var b = SampleB();
        var r = CameraState3D.Lerp(a, b, 0f);

        Assert.Equal(a.Position, r.Position);
        Assert.Equal(a.FieldOfView, r.FieldOfView, 5);
        Assert.Equal(a.NearClip, r.NearClip, 5);
        Assert.Equal(a.FarClip, r.FarClip, 5);
        Assert.Equal(a.Dutch, r.Dutch, 5);
        Assert.Equal(a.Lens, r.Lens);
        AssertQuatClose(a.Rotation, r.Rotation);
    }

    [Fact]
    public void Lerp_AtOne_ReturnsB()
    {
        var a = SampleA();
        var b = SampleB();
        var r = CameraState3D.Lerp(a, b, 1f);

        Assert.Equal(b.Position, r.Position);
        Assert.Equal(b.FieldOfView, r.FieldOfView, 5);
        Assert.Equal(b.NearClip, r.NearClip, 5);
        Assert.Equal(b.FarClip, r.FarClip, 5);
        Assert.Equal(b.Dutch, r.Dutch, 5);
        Assert.Equal(b.Lens, r.Lens);
        AssertQuatClose(b.Rotation, r.Rotation);
    }

    [Fact]
    public void Lerp_AtHalf_PositionAndScalarsAreMidpoint()
    {
        var a = SampleA();
        var b = SampleB();
        var r = CameraState3D.Lerp(a, b, 0.5f);

        Assert.Equal(new Vector3(5f, 10f, -15f), r.Position);
        Assert.Equal(60f, r.FieldOfView, 4); // 30 -> 90
        Assert.Equal(20f, r.Dutch, 4); // 0 -> 40
        Assert.Equal(0.2f, r.NearClip, 4); // 0.1 -> 0.3
        Assert.Equal(1000f, r.FarClip, 3); // 500 -> 1500
        Assert.Equal(30f, r.Lens.SensorHeight, 4); // 24 -> 36
        Assert.Equal(3.5f, r.Lens.Aperture, 4); // 1.5 -> 5.5
        Assert.Equal(7f, r.Lens.FocusDistance, 4); // 2 -> 12
        Assert.Equal(15f, r.Lens.BladeRotation, 4); // 0 -> 30
    }

    [Fact]
    public void Lerp_LensBladeCount_SwitchesAtHalf()
    {
        var a = SampleA();
        var b = SampleB();

        Assert.Equal(a.Lens.BladeCount, CameraState3D.Lerp(a, b, 0.49f).Lens.BladeCount);
        Assert.Equal(b.Lens.BladeCount, CameraState3D.Lerp(a, b, 0.5f).Lens.BladeCount);
    }

    [Fact]
    public void Lerp_Rotation_UsesSlerpMidpointIsHalfAngle()
    {
        // 0 deg -> 90 deg yaw, midpoint should be ~45 deg about +Y.
        var a = SampleA();
        var b = SampleB();
        var r = CameraState3D.Lerp(a, b, 0.5f);

        var expected = Quaternion.CreateFromAxisAngle(Vector3.UnitY, MathF.PI / 4f);
        AssertQuatClose(expected, r.Rotation);

        // Rotating +Z by the midpoint should yield a vector pointing 45 deg
        // between +Z and +X (i.e. components ~ (sin45, 0, cos45)).
        var forward = Vector3.Transform(Vector3.UnitZ, r.Rotation);
        Assert.Equal(MathF.Sqrt(0.5f), forward.X, 3);
        Assert.Equal(0f, forward.Y, 3);
        Assert.Equal(MathF.Sqrt(0.5f), forward.Z, 3);
    }

    [Fact]
    public void Lerp_AllowsFiniteOvershootProgress()
    {
        var a = SampleA();
        var b = SampleB();
        var r = CameraState3D.Lerp(a, b, 1.01f);

        Assert.True(r.Position.X > b.Position.X);
        Assert.True(r.FieldOfView > b.FieldOfView);
    }

    [Fact]
    public void Default_HasIdentityRotationAndSaneClips()
    {
        var d = CameraState3D.Default;
        Assert.Equal(Quaternion.Identity, d.Rotation);
        Assert.Equal(Vector3.Zero, d.Position);
        Assert.True(d.NearClip > 0f);
        Assert.True(d.FarClip > d.NearClip);
        Assert.True(d.FieldOfView > 0f);
        Assert.Equal(CameraLens.Default, d.Lens);
    }

    private static void AssertQuatClose(Quaternion expected, Quaternion actual)
    {
        // Quaternions q and -q represent the same rotation; compare via dot.
        float dot = MathF.Abs(Quaternion.Dot(Quaternion.Normalize(expected), Quaternion.Normalize(actual)));
        Assert.True(dot > 0.9995f, $"expected {expected}, got {actual} (|dot|={dot})");
    }
}
