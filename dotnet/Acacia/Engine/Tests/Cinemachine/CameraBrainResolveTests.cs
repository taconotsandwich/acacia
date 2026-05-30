using System.Collections.Generic;
using System.Numerics;
using Acacia.Engine.Cinemachine;
using Acacia.Engine.Tweening;
using Xunit;

namespace Acacia.Engine.Tests.Cinemachine;

/// <summary>
/// Exercises the pure resolve+blend core of <see cref="CameraBrain"/> directly,
/// without a running App. These cover priority tiebreak determinism, blend
/// continuity at interruption, and the no-VCams failure mode.
/// </summary>
public class CameraBrainResolveTests
{
    private static CameraState StateAt(Vector3 position) => new CameraState
    {
        Position = position,
        Rotation = Quaternion.Identity,
        FieldOfView = 60f,
        NearClip = 0.1f,
        FarClip = 1000f,
        Dutch = 0f,
        PositionDamping = Vector3.Zero,
        RotationDamping = Vector3.Zero,
        RawPosition = position,
        RawRotation = Quaternion.Identity,
    };

    private static CameraBrain.Candidate Candidate(int priority, ulong index, Vector3 position) =>
        new CameraBrain.Candidate(priority, index, StateAt(position));

    // Priority uniqueness (P2): a tied max priority deterministically selects the
    // lowest entity index, stable across repeated calls.
    [Fact]
    public void Resolve_TiedMaxPriority_SelectsLowestEntityIndex_Deterministically()
    {
        var brain = new CameraBrain { DefaultBlendDuration = 0f };

        // Five candidates all at the maximum priority, deliberately out of index order.
        var candidates = new List<CameraBrain.Candidate>
        {
            Candidate(10, 40, new Vector3(40, 0, 0)),
            Candidate(10, 10, new Vector3(10, 0, 0)),
            Candidate(10, 50, new Vector3(50, 0, 0)),
            Candidate(10, 20, new Vector3(20, 0, 0)),
            Candidate(10, 30, new Vector3(30, 0, 0)),
        };

        // With an instant blend (duration 0) the output equals the winner's state.
        for (int frame = 0; frame < 100; frame++)
        {
            CameraState output = brain.Resolve(candidates, 0.016f);
            Assert.Equal(10UL, brain.ActiveVCam);
            Assert.Equal(new Vector3(10, 0, 0), output.Position);
        }
    }

    [Fact]
    public void Resolve_HigherPriorityBeatsLowerIndex()
    {
        var brain = new CameraBrain { DefaultBlendDuration = 0f };

        var candidates = new List<CameraBrain.Candidate>
        {
            Candidate(1, 1, new Vector3(1, 0, 0)),   // lowest index, but lower priority
            Candidate(5, 99, new Vector3(99, 0, 0)), // highest priority wins
        };

        CameraState output = brain.Resolve(candidates, 0.016f);
        Assert.Equal(99UL, brain.ActiveVCam);
        Assert.Equal(new Vector3(99, 0, 0), output.Position);
    }

    // No-VCams (FM #1): zero candidates returns a safe no-op state and never throws.
    [Fact]
    public void Resolve_NoCandidates_ReturnsSafeStateAndNeverThrows()
    {
        var brain = new CameraBrain();

        CameraState output = default;
        var ex = Record.Exception(() =>
        {
            for (int i = 0; i < 10; i++)
                output = brain.Resolve(new List<CameraBrain.Candidate>(), 0.016f);
        });

        Assert.Null(ex);
        Assert.False(brain.IsBlending);
        Assert.Equal(0UL, brain.ActiveVCam);
        // Never resolved a real VCam, so the output is the identity default.
        Assert.Equal(CameraState.Default.Position, output.Position);
        Assert.Equal(CameraState.Default.FieldOfView, output.FieldOfView);
    }

    [Fact]
    public void Resolve_NullCandidates_ReturnsSafeStateAndNeverThrows()
    {
        var brain = new CameraBrain();
        var ex = Record.Exception(() => brain.Resolve(null!, 0.016f));
        Assert.Null(ex);
        Assert.False(brain.IsBlending);
    }

    // Blend continuity at interruption (P1 + Integration #2): blend A->B; at ~50%
    // interrupt with C; the output at the interrupt frame equals Lerp(A,B,ease(t)),
    // and the next frame blends from that exact value with no pop.
    [Fact]
    public void Resolve_InterruptMidBlend_IsContinuous_NoPop()
    {
        const float dt = 0.1f;
        const float duration = 1.0f;
        const Ease ease = Ease.InOutQuad;

        var a = new Vector3(0, 0, 0);
        var b = new Vector3(10, 0, 0);
        var c = new Vector3(-20, 5, 0);

        var brain = new CameraBrain
        {
            DefaultBlendDuration = duration,
            DefaultBlendEase = ease,
        };

        var aOnly = new List<CameraBrain.Candidate> { Candidate(10, 1, a) };
        // B wins by priority over A.
        var withB = new List<CameraBrain.Candidate>
        {
            Candidate(10, 1, a),
            Candidate(20, 2, b),
        };
        // C wins by priority over both.
        var withC = new List<CameraBrain.Candidate>
        {
            Candidate(10, 1, a),
            Candidate(20, 2, b),
            Candidate(30, 3, c),
        };

        // Frame 0: settle on A (first activation snaps, no blend).
        CameraState s0 = brain.Resolve(aOnly, dt);
        Assert.Equal(a, s0.Position);
        Assert.False(brain.IsBlending);

        // Start blending A -> B. Advance to ~50% (5 frames of dt=0.1 over 1.0s).
        Vector3 lastPos = a;
        float maxDelta = 0f;
        for (int i = 0; i < 5; i++)
        {
            CameraState s = brain.Resolve(withB, dt);
            float delta = (s.Position - lastPos).Length();
            maxDelta = MathF.Max(maxDelta, delta);
            lastPos = s.Position;
        }

        // After 5 frames elapsed == 0.5, t == 0.5.
        Assert.True(brain.IsBlending);
        float tAtInterrupt = 0.5f;
        float easedAtInterrupt = EaseEvaluator.Evaluate(ease, tAtInterrupt);
        Vector3 expectedInterruptPos = Vector3.Lerp(a, b, easedAtInterrupt);
        Assert.Equal(expectedInterruptPos.X, lastPos.X, 4);
        Assert.Equal(expectedInterruptPos.Y, lastPos.Y, 4);
        Assert.Equal(expectedInterruptPos.Z, lastPos.Z, 4);

        Vector3 stateAtInterrupt = lastPos;

        // Interrupt: C wins. The first post-interrupt frame must begin blending FROM
        // the exact interrupted value (continuity), i.e. one dt's worth of easing
        // toward C starting at stateAtInterrupt.
        CameraState afterInterrupt = brain.Resolve(withC, dt);
        // ActiveVCam is the winning entity index (C's index is 3), not its priority.
        Assert.Equal(3UL, brain.ActiveVCam);

        float tFirst = dt / duration; // 0.1
        float easedFirst = EaseEvaluator.Evaluate(ease, tFirst);
        Vector3 expectedAfter = Vector3.Lerp(stateAtInterrupt, c, easedFirst);
        Assert.Equal(expectedAfter.X, afterInterrupt.Position.X, 4);
        Assert.Equal(expectedAfter.Y, afterInterrupt.Position.Y, 4);
        Assert.Equal(expectedAfter.Z, afterInterrupt.Position.Z, 4);

        // The rigorous no-pop proof is C0 continuity: every post-interrupt frame must
        // equal the analytic interpolation Lerp(snapshot, C, ease(elapsed/duration))
        // from the EXACT interrupted value. Drive to completion and verify each frame.
        // We also guard against a genuine pop with a per-frame delta bound. A pure
        // linear blend caps the step at vAvg = max(|A-C|,|B-C|) * dt/duration; an
        // eased curve's instantaneous slope can exceed the average, and InOutQuad
        // peaks at 2x the linear rate at t=0.5, so the valid per-frame bound is
        // 2 * vAvg. This still rejects the ~23-unit discontinuity an actual pop to C
        // would produce.
        float vAvg = MathF.Max((a - c).Length(), (b - c).Length()) * dt / duration;
        float popBound = 2f * vAvg + 1e-3f;

        float interruptStep = (afterInterrupt.Position - stateAtInterrupt).Length();
        Assert.True(
            interruptStep <= popBound,
            $"interrupt step {interruptStep} exceeded pop bound {popBound}");

        lastPos = afterInterrupt.Position;
        float elapsed = dt;
        for (int i = 0; i < 20; i++)
        {
            CameraState s = brain.Resolve(withC, dt);
            elapsed += dt;

            float tNow = MathF.Min(elapsed / duration, 1f);
            float easedNow = EaseEvaluator.Evaluate(ease, tNow);
            Vector3 analytic = Vector3.Lerp(stateAtInterrupt, c, easedNow);
            Assert.Equal(analytic.X, s.Position.X, 4);
            Assert.Equal(analytic.Y, s.Position.Y, 4);
            Assert.Equal(analytic.Z, s.Position.Z, 4);

            float delta = (s.Position - lastPos).Length();
            Assert.True(
                delta <= popBound,
                $"frame {i}: delta {delta} exceeded pop bound {popBound}");
            lastPos = s.Position;
        }

        // Blend resolves to C.
        Assert.Equal(c.X, lastPos.X, 3);
        Assert.Equal(c.Y, lastPos.Y, 3);
        Assert.False(brain.IsBlending);
    }
}
