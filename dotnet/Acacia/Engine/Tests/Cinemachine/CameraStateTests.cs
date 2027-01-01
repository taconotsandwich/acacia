using System.Numerics;
using Acacia.Engine.Cameras;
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
            Dutch = 0f,
            Lens = new CameraLens
            {
                FieldOfView = 0.5f,
                FarClip = 500f,
                Aperture = 1.5f,
                FocusDistance = 2f,
            },
        };

    private static CameraState3D SampleB() =>
        new CameraState3D
        {
            Position = new Vector3(10f, 20f, -30f),
            Rotation = Quaternion.CreateFromAxisAngle(Vector3.UnitY, MathF.PI / 2f), // 90 deg yaw
            Dutch = 40f,
            Lens = new CameraLens
            {
                FieldOfView = 1.5f,
                NearClip = 0.3f,
                FarClip = 1500f,
                SensorHeight = 36f,
                Aperture = 5.5f,
                FocusDistance = 12f,
                BladeCount = 9,
                BladeRotation = 30f,
                BladeCurvature = 0.5f,
            },
        };

    [Fact]
    public void Lerp_AtZero_ReturnsA()
    {
        var a = SampleA();
        var b = SampleB();
        var r = CameraState3D.Lerp(a, b, 0f);

        Assert.Equal(a.Position, r.Position);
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
        Assert.Equal(20f, r.Dutch, 4); // 0 -> 40
        Assert.Equal(1f, r.Lens.FieldOfView, 4); // 0.5 -> 1.5
        Assert.Equal(0.2f, r.Lens.NearClip, 4); // 0.1 -> 0.3
        Assert.Equal(1000f, r.Lens.FarClip, 3); // 500 -> 1500
        Assert.Equal(30f, r.Lens.SensorHeight, 4); // 24 -> 36
        Assert.Equal(3.5f, r.Lens.Aperture, 4); // 1.5 -> 5.5
        Assert.Equal(7f, r.Lens.FocusDistance, 4); // 2 -> 12
        Assert.Equal(15f, r.Lens.BladeRotation, 4); // 0 -> 30
        Assert.Equal(0.25f, r.Lens.BladeCurvature, 4); // 0 -> 0.5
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
        Assert.True(r.Lens.FieldOfView > b.Lens.FieldOfView);
    }

    [Fact]
    public void Lerp_SaturatesLensOvershootToAllowedRanges()
    {
        float minPositive = BitConverter.UInt32BitsToSingle(0x0080_0000u);
        float maxFov = MathF.BitDecrement(MathF.PI);

        // Field of view, sensor height, aperture, and focus distance under- and overshoot.
        CameraState3D narrow = SampleA();
        narrow.Lens = new CameraLens
        {
            FieldOfView = 0.2f,
            FarClip = 500f,
            SensorHeight = 1f,
            Aperture = 0.5f,
            FocusDistance = 0.2f,
        };
        CameraState3D wide = SampleB();
        wide.Lens = new CameraLens
        {
            FieldOfView = 3.0f,
            NearClip = 5f,
            FarClip = 1500f,
            SensorHeight = 70f,
            Aperture = 32f,
            FocusDistance = 100f,
            BladeCount = 9,
            BladeRotation = 45f,
        };

        CameraState3D under = CameraState3D.Lerp(narrow, wide, -0.2f);
        Assert.Equal(minPositive, under.Lens.FieldOfView);
        Assert.Equal(minPositive, under.Lens.NearClip);
        Assert.Equal(minPositive, under.Lens.SensorHeight);
        Assert.Equal(minPositive, under.Lens.Aperture);
        Assert.Equal(minPositive, under.Lens.FocusDistance);
        CinemachineGuards.RequireCameraState3D(under, nameof(under));

        CameraState3D over = CameraState3D.Lerp(narrow, wide, 1.2f);
        Assert.Equal(maxFov, over.Lens.FieldOfView);
        CinemachineGuards.RequireCameraState3D(over, nameof(over));

        // Constant far plane: near clip overshooting past it clamps below far without moving far.
        CameraState3D fixedFarA = SampleA();
        fixedFarA.Lens = CameraLens.Default with { NearClip = 0.1f, FarClip = 10f };
        CameraState3D fixedFarB = SampleA();
        fixedFarB.Lens = CameraLens.Default with { NearClip = 9f, FarClip = 10f };
        CameraState3D fixedFarCross = CameraState3D.Lerp(fixedFarA, fixedFarB, 1.5f);
        Assert.Equal(10f, fixedFarCross.Lens.FarClip);
        Assert.Equal(MathF.BitDecrement(10f), fixedFarCross.Lens.NearClip);
        CinemachineGuards.RequireCameraState3D(fixedFarCross, nameof(fixedFarCross));

        // Constant near plane: far clip overshooting below it clamps above near without moving near.
        CameraState3D fixedNearA = SampleA();
        fixedNearA.Lens = CameraLens.Default with { NearClip = 0.5f, FarClip = 100f };
        CameraState3D fixedNearB = SampleA();
        fixedNearB.Lens = CameraLens.Default with { NearClip = 0.5f, FarClip = 2f };
        CameraState3D fixedNearCross = CameraState3D.Lerp(fixedNearA, fixedNearB, 1.5f);
        Assert.Equal(0.5f, fixedNearCross.Lens.NearClip);
        Assert.Equal(MathF.BitIncrement(0.5f), fixedNearCross.Lens.FarClip);
        CinemachineGuards.RequireCameraState3D(fixedNearCross, nameof(fixedNearCross));

        // Converging near/far planes that cross while both remain positive.
        CameraState3D convA = SampleA();
        convA.Lens = CameraLens.Default with { NearClip = 1f, FarClip = 10f };
        CameraState3D convB = SampleA();
        convB.Lens = CameraLens.Default with { NearClip = 5f, FarClip = 6f };
        CameraState3D convCross = CameraState3D.Lerp(convA, convB, 1.5f);
        Assert.Equal(5.5f, convCross.Lens.NearClip);
        Assert.Equal(MathF.BitIncrement(5.5f), convCross.Lens.FarClip);
        CinemachineGuards.RequireCameraState3D(convCross, nameof(convCross));

        // Negative overshoot pushing far below near.
        CameraState3D negA = SampleA();
        negA.Lens = CameraLens.Default with { NearClip = 1f, FarClip = 2f };
        CameraState3D negB = SampleA();
        negB.Lens = CameraLens.Default with { NearClip = 0.1f, FarClip = 100f };
        CameraState3D negCross = CameraState3D.Lerp(negA, negB, -0.1f);
        Assert.True(negCross.Lens.FarClip > negCross.Lens.NearClip);
        CinemachineGuards.RequireCameraState3D(negCross, nameof(negCross));

        // Extreme upper saturation and parallel clip planes at huge finite t.
        CameraState3D upperB = SampleB();
        upperB.Lens = new CameraLens
        {
            FieldOfView = maxFov,
            NearClip = 1e38f,
            FarClip = float.MaxValue,
            SensorHeight = float.MaxValue,
            Aperture = float.MaxValue,
            FocusDistance = float.MaxValue,
            BladeCount = 7,
            BladeRotation = float.MaxValue,
        };
        upperB.Position = new Vector3(float.MaxValue, -float.MaxValue, float.MaxValue);
        upperB.Dutch = float.MaxValue;
        CameraState3D upper = CameraState3D.Lerp(narrow, upperB, 5f);
        Assert.Equal(MathF.BitDecrement(float.MaxValue), upper.Lens.NearClip);
        Assert.Equal(float.MaxValue, upper.Lens.FarClip);
        Assert.Equal(float.MaxValue, upper.Lens.SensorHeight);
        CinemachineGuards.RequireCameraState3D(upper, nameof(upper));

        CameraState3D parA = SampleA();
        parA.Lens = CameraLens.Default with { NearClip = 1f, FarClip = 2f };
        CameraState3D parB = SampleA();
        parB.Lens = CameraLens.Default with { NearClip = 10f, FarClip = 11f };
        CameraState3D parallel = CameraState3D.Lerp(parA, parB, 1e20f);
        Assert.True(parallel.Lens.FarClip > parallel.Lens.NearClip);
        CinemachineGuards.RequireCameraState3D(parallel, nameof(parallel));

        // Identical rotation at huge finite t must not collapse to a zero quaternion.
        CameraState3D sameRot = CameraState3D.Lerp(parA, parB, 1e8f);
        CinemachineGuards.RequireCameraState3D(sameRot, nameof(sameRot));
    }

    [Fact]
    public void Default_HasIdentityRotationAndSaneClips()
    {
        var d = CameraState3D.Default;
        Assert.Equal(Quaternion.Identity, d.Rotation);
        Assert.Equal(Vector3.Zero, d.Position);
        Assert.Equal(CameraLens.Default, d.Lens);
        Assert.Equal(d, default);
        Assert.Equal(d, new CameraState3D { Rotation = Quaternion.Identity, Lens = CameraLens.Default });
        Assert.Equal(MathF.PI / 3f, d.Lens.FieldOfView);
        Assert.True(d.Lens.NearClip > 0f);
        Assert.True(d.Lens.FarClip > d.Lens.NearClip);
    }

    private static void AssertQuatClose(Quaternion expected, Quaternion actual)
    {
        // Quaternions q and -q represent the same rotation; compare via dot.
        float dot = MathF.Abs(Quaternion.Dot(Quaternion.Normalize(expected), Quaternion.Normalize(actual)));
        Assert.True(dot > 0.9995f, $"expected {expected}, got {actual} (|dot|={dot})");
    }
}
