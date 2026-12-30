using System.Numerics;
using Acacia.Engine.Cameras;
using Acacia.Engine.Cameras2D;
using Acacia.Engine.Curves;
using Acacia.Engine.Mathematics;
using Xunit;

namespace Acacia.Engine.Tests.Cinemachine;

public class CameraBlend2DTests
{
    private static CameraState2D At(float x) =>
        new()
        {
            Position = new Vector2(x, 0f),
            Rotation = 0f,
            Zoom = 1f,
            BackgroundColor = Color.Black,
        };

    [Fact]
    public void FirstTarget_SnapsImmediately_NoBlend()
    {
        var sm = new CameraBlend2D();
        sm.SetTarget(At(5f), 1.0f, Ease.Linear);

        Assert.False(sm.IsBlending);
        Assert.Equal(5f, sm.Output.Position.X);
        Assert.Equal(1f, sm.Progress);
    }

    [Fact]
    public void Blend_LinearReachesTargetAtDuration()
    {
        var sm = new CameraBlend2D();
        sm.Snap(At(0f));
        sm.SetTarget(At(10f), 1.0f, Ease.Linear);

        sm.Advance(0.5f);
        Assert.True(sm.IsBlending);
        Assert.Equal(5f, sm.Output.Position.X, 4);

        sm.Advance(0.5f);
        Assert.False(sm.IsBlending);
        Assert.Equal(10f, sm.Output.Position.X, 4);
    }

    [Fact]
    public void ZeroDuration_IsInstantCut()
    {
        var sm = new CameraBlend2D();
        sm.Snap(At(0f));
        sm.SetTarget(At(7f), 0f, Ease.Linear);

        Assert.False(sm.IsBlending);
        Assert.Equal(7f, sm.Output.Position.X);
    }

    [Fact]
    public void InterruptMidBlend_SnapshotsCurrentAsFrom()
    {
        var sm = new CameraBlend2D();
        sm.Snap(At(0f));
        sm.SetTarget(At(10f), 1.0f, Ease.Linear);
        sm.Advance(0.5f);
        float snapshot = sm.Output.Position.X;
        Assert.Equal(5f, snapshot, 4);

        sm.SetTarget(At(-10f), 1.0f, Ease.Linear);
        Assert.Equal(snapshot, sm.Output.Position.X, 4);

        sm.Advance(0.25f);
        Assert.Equal(1.25f, sm.Output.Position.X, 4);
    }

    [Fact]
    public void Retarget_BeforeInit_SnapsImmediately_NoBlend()
    {
        var sm = new CameraBlend2D();
        sm.Retarget(At(3f));

        Assert.False(sm.IsBlending);
        Assert.Equal(3f, sm.Output.Position.X);
        Assert.Equal(1f, sm.Progress);
    }

    [Fact]
    public void Retarget_WhileSettled_TracksPoseDirectly_NoBlend()
    {
        var sm = new CameraBlend2D();
        sm.Snap(At(0f));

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
        var sm = new CameraBlend2D();
        sm.Snap(At(0f));

        sm.SetTarget(At(10f), 1.0f, Ease.Linear);
        for (int i = 0; i < 10; i++)
        {
            sm.Retarget(At(10f + i));
            sm.Advance(0.1f);
        }

        Assert.False(sm.IsBlending);
        Assert.Equal(1f, sm.Progress);
        Assert.Equal(19f, sm.Output.Position.X, 4);
    }

    [Fact]
    public void OvershootingEases_KeepBlendedZoomValidAndAllowMidOvershootInterruption()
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
            Ease.CubicBezier(0.5f, -2f, 0.5f, 3f),
        ];

        CameraState2D low = At(0f);
        low.Zoom = 0.2f;
        CameraState2D high = At(10f);
        high.Zoom = 20f;
        CameraState2D interruptTarget = At(-5f);
        interruptTarget.Zoom = 2f;

        foreach (Ease ease in eases)
        {
            foreach ((CameraState2D from, CameraState2D to) in new[] { (low, high), (high, low) })
            {
                var blend = new CameraBlend2D();
                blend.Snap(from);
                blend.SetTarget(to, 1.0f, ease);

                for (int step = 0; step < 64; step++)
                {
                    CameraState2D output = blend.Advance(1f / 64f);
                    CinemachineGuards.RequireCameraState2D(output, nameof(output));
                }

                Assert.False(blend.IsBlending);
                Assert.Equal(to.Zoom, blend.Output.Zoom);

                // Interrupting mid-overshoot snapshots the clamped output as the next origin.
                blend.Snap(from);
                blend.SetTarget(to, 1.0f, ease);
                for (int step = 0; step < 16; step++)
                    CinemachineGuards.RequireCameraState2D(blend.Advance(1f / 64f), "preInterrupt");
                blend.SetTarget(interruptTarget, 0.5f, ease);
                for (int step = 0; step < 32; step++)
                    CinemachineGuards.RequireCameraState2D(blend.Advance(1f / 64f), "postInterrupt");
                Assert.False(blend.IsBlending);
                Assert.Equal(interruptTarget.Zoom, blend.Output.Zoom);
            }
        }
    }
}
