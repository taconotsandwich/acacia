using System.Numerics;
using Acacia.Engine.Cameras;
using Acacia.Engine.Cameras3D;
using Acacia.Engine.Curves;
using Acacia.Engine.Rendering3D;
using Xunit;

namespace Acacia.Engine.Tests.Cinemachine;

/// <summary>
/// Direct unit tests for the engine-free <see cref="CameraBlend3D"/>.
/// </summary>
public class CameraBlendTests
{
    private static CameraState3D At(float x) =>
        new CameraState3D
        {
            Position = new Vector3(x, 0, 0),
            Rotation = Quaternion.Identity,
            Lens = CameraLens.Default,
        };

    [Fact]
    public void FirstTarget_SnapsImmediately_NoBlend()
    {
        var sm = new CameraBlend3D();
        sm.SetTarget(At(5f), 1.0f, Ease.Linear);

        Assert.False(sm.IsBlending);
        Assert.Equal(5f, sm.Output.Position.X);
        Assert.Equal(1f, sm.Progress);
    }

    [Fact]
    public void Blend_LinearReachesTargetAtDuration()
    {
        var sm = new CameraBlend3D();
        sm.Snap(At(0f));
        sm.SetTarget(At(10f), 1.0f, Ease.Linear);

        // Halfway.
        sm.Advance(0.5f);
        Assert.True(sm.IsBlending);
        Assert.Equal(5f, sm.Output.Position.X, 4);

        // Complete.
        sm.Advance(0.5f);
        Assert.False(sm.IsBlending);
        Assert.Equal(10f, sm.Output.Position.X, 4);
    }

    [Fact]
    public void ZeroDuration_IsInstantCut()
    {
        var sm = new CameraBlend3D();
        sm.Snap(At(0f));
        sm.SetTarget(At(7f), 0f, Ease.Linear);

        Assert.False(sm.IsBlending);
        Assert.Equal(7f, sm.Output.Position.X);
    }

    [Fact]
    public void SameTarget_DoesNotRestartBlend()
    {
        var sm = new CameraBlend3D();
        sm.Snap(At(0f));
        sm.SetTarget(At(10f), 1.0f, Ease.Linear);
        sm.Advance(0.5f);
        float mid = sm.Output.Position.X;

        // Re-issuing the same target must not snap the from back to the current
        // output or reset progress.
        sm.SetTarget(At(10f), 1.0f, Ease.Linear);
        sm.Advance(0.0f);
        Assert.Equal(mid, sm.Output.Position.X, 4);
        Assert.True(sm.IsBlending);
    }

    [Fact]
    public void InterruptMidBlend_SnapshotsCurrentAsFrom()
    {
        var sm = new CameraBlend3D();
        sm.Snap(At(0f));
        sm.SetTarget(At(10f), 1.0f, Ease.Linear);
        sm.Advance(0.5f); // output at x = 5 (linear)
        float snapshot = sm.Output.Position.X;
        Assert.Equal(5f, snapshot, 4);

        // Interrupt toward a new target. The blend must restart FROM the snapshot.
        sm.SetTarget(At(-10f), 1.0f, Ease.Linear);

        // Immediately after interruption (before advancing) the output is unchanged.
        Assert.Equal(snapshot, sm.Output.Position.X, 4);

        // One quarter of the way to -10 from +5 => 5 + (-15)*0.25 = 1.25.
        sm.Advance(0.25f);
        Assert.Equal(1.25f, sm.Output.Position.X, 4);
    }

    [Fact]
    public void Retarget_BeforeInit_SnapsImmediately_NoBlend()
    {
        var sm = new CameraBlend3D();
        sm.Retarget(At(3f));

        Assert.False(sm.IsBlending);
        Assert.Equal(3f, sm.Output.Position.X);
        Assert.Equal(1f, sm.Progress);
    }

    [Fact]
    public void Retarget_WhileSettled_TracksPoseDirectly_NoBlend()
    {
        var sm = new CameraBlend3D();
        sm.Snap(At(0f));

        // The same live VCam moves: the output follows its pose exactly, no blend.
        sm.Retarget(At(5f));
        Assert.False(sm.IsBlending);
        Assert.Equal(5f, sm.Output.Position.X, 4);

        sm.Retarget(At(8f));
        Assert.False(sm.IsBlending);
        Assert.Equal(8f, sm.Output.Position.X, 4);
    }

    [Fact]
    public void Retarget_EveryFrameWhileBlending_PreservesTimerAndSettles()
    {
        var sm = new CameraBlend3D();
        sm.Snap(At(0f));

        // A real blend is in flight; then the live VCam nudges every frame. Retarget
        // must NOT reset the timer, so the blend completes after its duration instead
        // of restarting forever (the regression this fix addresses).
        sm.SetTarget(At(10f), 1.0f, Ease.Linear);
        for (int i = 0; i < 10; i++)
        {
            sm.Retarget(At(10f + i));
            sm.Advance(0.1f);
        }

        Assert.False(sm.IsBlending);
        Assert.Equal(1f, sm.Progress);
        Assert.Equal(19f, sm.Output.Position.X, 4); // settled on the latest pose
    }

    [Fact]
    public void OvershootingEases_KeepBlendedLensValidAndAllowMidOvershootInterruption()
    {
        Ease[] eases =
        [
            Ease.InBack,
            Ease.OutBack,
            Ease.InOutBack,
            Ease.InElastic,
            Ease.OutElastic,
            Ease.InOutElastic,
            Ease.Spring,
            Ease.Back(EaseDirection.Out, 5f),
            Ease.Back(EaseDirection.InOut, float.MaxValue),
            Ease.Elastic(EaseDirection.InOut, 2f, 0.3f),
            Ease.CubicBezier(0.5f, -2f, 0.5f, 3f),
        ];

        CameraState3D stateA = new()
        {
            Position = Vector3.Zero,
            Rotation = Quaternion.Identity,
            Dutch = 0f,
            Lens = new CameraLens
            {
                FieldOfView = 0.15f,
                FarClip = 10f,
                SensorHeight = 1f,
                Aperture = 0.5f,
                FocusDistance = 0.2f,
            },
        };
        CameraState3D stateB = new()
        {
            Position = new Vector3(10f, 5f, -3f),
            Rotation = Quaternion.CreateFromAxisAngle(Vector3.UnitY, MathF.PI / 2f),
            Dutch = 25f,
            Lens = new CameraLens
            {
                FieldOfView = 3.05f,
                NearClip = 9f,
                FarClip = 10f,
                SensorHeight = 70f,
                Aperture = 32f,
                FocusDistance = 100f,
                BladeCount = 7,
                BladeRotation = 45f,
            },
        };
        CameraState3D interruptTarget = At(2f);

        foreach (Ease ease in eases)
        {
            foreach ((CameraState3D from, CameraState3D to) in new[] { (stateA, stateB), (stateB, stateA) })
            {
                var blend = new CameraBlend3D();
                blend.Snap(from);
                blend.SetTarget(to, 1.0f, ease);

                for (int step = 0; step < 64; step++)
                {
                    CameraState3D output = blend.Advance(1f / 64f);
                    CinemachineGuards.RequireCameraState3D(output, nameof(output));
                }

                Assert.False(blend.IsBlending);
                Assert.Equal(to.Lens, blend.Output.Lens);

                blend.Snap(from);
                blend.SetTarget(to, 1.0f, ease);
                for (int step = 0; step < 16; step++)
                    CinemachineGuards.RequireCameraState3D(blend.Advance(1f / 64f), "preInterrupt");
                blend.SetTarget(interruptTarget, 0.5f, ease);
                for (int step = 0; step < 32; step++)
                    CinemachineGuards.RequireCameraState3D(blend.Advance(1f / 64f), "postInterrupt");
                Assert.False(blend.IsBlending);
                Assert.Equal(interruptTarget.Lens, blend.Output.Lens);
            }
        }
    }
}
