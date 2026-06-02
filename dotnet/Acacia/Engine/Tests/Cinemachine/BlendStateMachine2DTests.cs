using System.Numerics;
using Acacia.Engine.Cinemachine;
using Acacia.Engine.Tweening;
using Xunit;

namespace Acacia.Engine.Tests.Cinemachine;

public class BlendStateMachine2DTests
{
    private static CameraState2D At(float x) => new()
    {
        Position = new Vector2(x, 0f),
        Rotation = 0f,
        Zoom = 1f + x,
        Background = new Vector4(0f, 0f, 0f, 1f),
        RawPosition = new Vector2(x, 0f),
        RawRotation = 0f,
    };

    [Fact]
    public void FirstTarget_SnapsImmediately_NoBlend()
    {
        var sm = new BlendStateMachine2D();
        sm.SetTarget(At(5f), 1.0f, Ease.Linear);

        Assert.False(sm.IsBlending);
        Assert.Equal(5f, sm.Output.Position.X);
        Assert.Equal(1f, sm.Progress);
    }

    [Fact]
    public void Blend_LinearReachesTargetAtDuration()
    {
        var sm = new BlendStateMachine2D();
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
        var sm = new BlendStateMachine2D();
        sm.Snap(At(0f));
        sm.SetTarget(At(7f), 0f, Ease.Linear);

        Assert.False(sm.IsBlending);
        Assert.Equal(7f, sm.Output.Position.X);
    }

    [Fact]
    public void InterruptMidBlend_SnapshotsCurrentAsFrom()
    {
        var sm = new BlendStateMachine2D();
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
        var sm = new BlendStateMachine2D();
        sm.Retarget(At(3f));

        Assert.False(sm.IsBlending);
        Assert.Equal(3f, sm.Output.Position.X);
        Assert.Equal(1f, sm.Progress);
    }

    [Fact]
    public void Retarget_WhileSettled_TracksPoseDirectly_NoBlend()
    {
        var sm = new BlendStateMachine2D();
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
        var sm = new BlendStateMachine2D();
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
}
