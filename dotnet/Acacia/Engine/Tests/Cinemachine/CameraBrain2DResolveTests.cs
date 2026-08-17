using System.Collections.Generic;
using System.Numerics;
using Acacia.Engine.Cameras;
using Acacia.Engine.Cameras2D;
using Acacia.Engine.Tweening;
using Xunit;

namespace Acacia.Engine.Tests.Cinemachine;

public class CameraBrain2DResolveTests
{
    private static CameraState2D StateAt(Vector2 position) => new()
    {
        Position = position,
        Rotation = 0f,
        Zoom = 1f,
        Background = new Vector4(0f, 0f, 0f, 1f),
    };

    private static CameraBrain2D.Candidate Candidate(int priority, ulong index, Vector2 position) =>
        new(priority, index, StateAt(position));

    // The brain's blend configuration lives in woven blob-backed fields, so a
    // detached brain is built through the test blob harness and every config
    // field Resolve validates is assigned explicitly (a detached blob starts
    // zeroed; attach-time schema defaults do not apply here).
    private static CameraBrain2D MakeBrain(float blendDuration, Ease ease = Ease.Linear)
    {
        var brain = DetachedScripts.Create<CameraBrain2D>();
        brain.DefaultBlendDuration = blendDuration;
        brain.DefaultBlendEase = ease;
        brain.ChannelMask = CameraChannel.Default;
        return brain;
    }

    [Fact]
    public void Resolve_TiedMaxPriority_SelectsLowestEntityIndex_Deterministically()
    {
        var brain = MakeBrain(0f);
        var candidates = new List<CameraBrain2D.Candidate>
        {
            Candidate(10, 40, new Vector2(40, 0)),
            Candidate(10, 10, new Vector2(10, 0)),
            Candidate(10, 20, new Vector2(20, 0)),
        };

        for (int frame = 0; frame < 20; frame++)
        {
            CameraState2D output = brain.Resolve(candidates, 0.016f);
            Assert.Equal(10UL, brain.ActiveVCam);
            Assert.Equal(new Vector2(10, 0), output.Position);
        }
    }

    [Fact]
    public void Resolve_NoCandidates_ReturnsSafeStateAndNeverThrows()
    {
        var brain = new CameraBrain2D();

        CameraState2D output = default;
        var ex = Record.Exception(() =>
        {
            for (int i = 0; i < 10; i++)
                output = brain.Resolve(new List<CameraBrain2D.Candidate>(), 0.016f);
        });

        Assert.Null(ex);
        Assert.False(brain.IsBlending);
        Assert.Equal(0UL, brain.ActiveVCam);
        Assert.Equal(CameraState2D.Default.Position, output.Position);
        Assert.Equal(CameraState2D.Default.Zoom, output.Zoom);
    }

    [Fact]
    public void Resolve_InterruptMidBlend_IsContinuous_NoPop()
    {
        const float dt = 0.1f;
        const float duration = 1.0f;

        var a = new Vector2(0, 0);
        var b = new Vector2(10, 0);
        var c = new Vector2(-20, 5);

        var brain = MakeBrain(duration);

        var aOnly = new List<CameraBrain2D.Candidate> { Candidate(10, 1, a) };
        var withB = new List<CameraBrain2D.Candidate>
        {
            Candidate(10, 1, a),
            Candidate(20, 2, b),
        };
        var withC = new List<CameraBrain2D.Candidate>
        {
            Candidate(10, 1, a),
            Candidate(20, 2, b),
            Candidate(30, 3, c),
        };

        CameraState2D s0 = brain.Resolve(aOnly, dt);
        Assert.Equal(a, s0.Position);
        Assert.False(brain.IsBlending);

        Vector2 lastPos = a;
        for (int i = 0; i < 5; i++)
            lastPos = brain.Resolve(withB, dt).Position;

        Assert.Equal(new Vector2(5f, 0f), lastPos);

        CameraState2D afterInterrupt = brain.Resolve(withC, dt);
        Assert.Equal(3UL, brain.ActiveVCam);

        Vector2 expectedAfter = Vector2.Lerp(lastPos, c, dt / duration);
        Assert.Equal(expectedAfter.X, afterInterrupt.Position.X, 4);
        Assert.Equal(expectedAfter.Y, afterInterrupt.Position.Y, 4);
    }

    // Same live VCam that merely moves must track exactly and never perpetually blend
    // (2D twin of the CameraBrain3D regression).
    [Fact]
    public void Resolve_SameLiveVCamMoving_TracksExactly_NeverPerpetuallyBlends()
    {
        const float dt = 0.1f;
        var brain = MakeBrain(1.0f);

        CameraState2D s0 = brain.Resolve(
            new List<CameraBrain2D.Candidate> { Candidate(10, 1, new Vector2(0, 0)) }, dt);
        Assert.Equal(0f, s0.Position.X);
        Assert.False(brain.IsBlending);

        for (int i = 1; i <= 30; i++)
        {
            CameraState2D s = brain.Resolve(
                new List<CameraBrain2D.Candidate> { Candidate(10, 1, new Vector2(i, 0)) }, dt);
            Assert.Equal(1UL, brain.ActiveVCam);
            Assert.False(brain.IsBlending);
            Assert.Equal((float)i, s.Position.X, 4);
        }
    }
}
