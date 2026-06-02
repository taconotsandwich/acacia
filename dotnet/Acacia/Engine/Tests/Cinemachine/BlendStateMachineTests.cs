using System.Numerics;
using Acacia.Engine.Cinemachine;
using Acacia.Engine.Tweening;
using Xunit;

namespace Acacia.Engine.Tests.Cinemachine;

/// <summary>
/// Direct unit tests for the engine-free <see cref="BlendStateMachine"/>.
/// </summary>
public class BlendStateMachineTests
{
    private static CameraState At(float x) => new CameraState
    {
        Position = new Vector3(x, 0, 0),
        Rotation = Quaternion.Identity,
        FieldOfView = 60f,
        NearClip = 0.1f,
        FarClip = 1000f,
        RawPosition = new Vector3(x, 0, 0),
        RawRotation = Quaternion.Identity,
    };

    [Fact]
    public void FirstTarget_SnapsImmediately_NoBlend()
    {
        var sm = new BlendStateMachine();
        sm.SetTarget(At(5f), 1.0f, Ease.Linear);

        Assert.False(sm.IsBlending);
        Assert.Equal(5f, sm.Output.Position.X);
        Assert.Equal(1f, sm.Progress);
    }

    [Fact]
    public void Blend_LinearReachesTargetAtDuration()
    {
        var sm = new BlendStateMachine();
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
        var sm = new BlendStateMachine();
        sm.Snap(At(0f));
        sm.SetTarget(At(7f), 0f, Ease.Linear);

        Assert.False(sm.IsBlending);
        Assert.Equal(7f, sm.Output.Position.X);
    }

    [Fact]
    public void SameTarget_DoesNotRestartBlend()
    {
        var sm = new BlendStateMachine();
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
        var sm = new BlendStateMachine();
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
        var sm = new BlendStateMachine();
        sm.Retarget(At(3f));

        Assert.False(sm.IsBlending);
        Assert.Equal(3f, sm.Output.Position.X);
        Assert.Equal(1f, sm.Progress);
    }

    [Fact]
    public void Retarget_WhileSettled_TracksPoseDirectly_NoBlend()
    {
        var sm = new BlendStateMachine();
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
        var sm = new BlendStateMachine();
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
}
