using System.Numerics;
using Acacia.Editor.Testing;
using Acacia.Engine.Cameras;
using Acacia.Engine.Cameras3D;
using Acacia.Engine.Curves;
using Acacia.Engine.Rendering3D;
using Acacia.Testing;
using Xunit;

namespace Acacia.Engine.Tests.Cinemachine;

/// <summary>
/// Exercises the pure resolve+blend core of <see cref="CameraBrain3D"/> directly,
/// without a running App. These cover priority tiebreak determinism, blend
/// continuity at interruption, and the no-VCams failure mode.
/// </summary>
[Collection(ScriptPacketDataPlaneCollection.Name)]
public class CameraBrainResolveTests : IDisposable
{
    /// <summary>
    /// Forgets the epochs that <see cref="DetachedScripts"/> answered with, far above those of a native world.
    /// </summary>
    public void Dispose() => ScriptOwnerCache.EvictAll();

    private static CameraState3D StateAt(Vector3 position) =>
        new CameraState3D
        {
            Position = position,
            Rotation = Quaternion.Identity,
            Dutch = 0f,
            Lens = CameraLens.Default,
        };

    private static CameraCandidate3D Candidate(int priority, ulong entityBits, Vector3 position) =>
        new CameraCandidate3D(priority, new Entity(entityBits), StateAt(position));

    // The brain's blend configuration lives in woven blob-backed fields, so a
    // detached brain is built through the test blob harness and every config
    // field Resolve validates is assigned explicitly (a detached blob starts
    // zeroed; attach-time schema defaults do not apply here).
    private static CameraBrain3D MakeBrain(float blendDuration, Ease ease = default)
    {
        var brain = DetachedScripts.Create<CameraBrain3D>();
        brain.DefaultBlendDuration = blendDuration;
        brain.DefaultBlendEase = ease;
        brain.ChannelMask = CameraChannel.Default;
        return brain;
    }

    // Priority uniqueness (P2): a tied max priority deterministically selects the
    // lowest entity, stable across repeated calls.
    [Fact]
    public void Resolve_TiedMaxPriority_SelectsLowestEntity_Deterministically()
    {
        var brain = MakeBrain(0f);

        // Five candidates all at the maximum priority, deliberately out of entity order.
        var candidates = new List<CameraCandidate3D>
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
            CameraState3D output = brain.Resolve(candidates, 0.016f);
            Assert.Equal(new Entity(10UL), brain.ActiveCamera);
            Assert.Equal(new Vector3(10, 0, 0), output.Position);
        }
    }

    [Fact]
    public void Resolve_HigherPriorityBeatsLowerEntity()
    {
        var brain = MakeBrain(0f);

        var candidates = new List<CameraCandidate3D>
        {
            Candidate(1, 1, new Vector3(1, 0, 0)), // lowest entity, but lower priority
            Candidate(5, 99, new Vector3(99, 0, 0)), // highest priority wins
        };

        CameraState3D output = brain.Resolve(candidates, 0.016f);
        Assert.Equal(new Entity(99UL), brain.ActiveCamera);
        Assert.Equal(new Vector3(99, 0, 0), output.Position);
    }

    // No-VCams (FM #1): zero candidates returns a safe no-op state and never throws.
    [Fact]
    public void Resolve_NoCandidates_ReturnsSafeStateAndNeverThrows()
    {
        var brain = new CameraBrain3D();

        CameraState3D output = default;
        var ex = Record.Exception(() =>
        {
            for (int i = 0; i < 10; i++)
                output = brain.Resolve(new List<CameraCandidate3D>(), 0.016f);
        });

        Assert.Null(ex);
        Assert.False(brain.IsBlending);
        Assert.Equal(default, brain.ActiveCamera);
        // Never resolved a real VCam, so the output is the identity default.
        Assert.Equal(CameraState3D.Default.Position, output.Position);
        Assert.Equal(CameraState3D.Default.Lens, output.Lens);
    }

    [Fact]
    public void Resolve_NullCandidates_Throws()
    {
        var brain = new CameraBrain3D();
        Assert.Throws<ArgumentNullException>(() => brain.Resolve(null!, 0.016f));
    }

    // Blend continuity at interruption (P1 + Integration #2): blend A->B; at ~50%
    // interrupt with C; the output at the interrupt frame equals Lerp(A,B,ease(t)),
    // and the next frame blends from that exact value with no pop.
    [Fact]
    public void Resolve_InterruptMidBlend_IsContinuous_NoPop()
    {
        const float dt = 0.1f;
        const float duration = 1.0f;
        Ease ease = Ease.InOutQuad;

        var a = new Vector3(0, 0, 0);
        var b = new Vector3(10, 0, 0);
        var c = new Vector3(-20, 5, 0);

        var brain = MakeBrain(duration, ease);

        var aOnly = new List<CameraCandidate3D> { Candidate(10, 1, a) };
        // B wins by priority over A.
        var withB = new List<CameraCandidate3D> { Candidate(10, 1, a), Candidate(20, 2, b) };
        // C wins by priority over both.
        var withC = new List<CameraCandidate3D> { Candidate(10, 1, a), Candidate(20, 2, b), Candidate(30, 3, c) };

        // Frame 0: settle on A (first activation snaps, no blend).
        CameraState3D s0 = brain.Resolve(aOnly, dt);
        Assert.Equal(a, s0.Position);
        Assert.False(brain.IsBlending);

        // Start blending A -> B. Advance to ~50% (5 frames of dt=0.1 over 1.0s).
        Vector3 lastPos = a;
        float maxDelta = 0f;
        for (int i = 0; i < 5; i++)
        {
            CameraState3D s = brain.Resolve(withB, dt);
            float delta = (s.Position - lastPos).Length();
            maxDelta = MathF.Max(maxDelta, delta);
            lastPos = s.Position;
        }

        // After 5 frames elapsed == 0.5, t == 0.5.
        Assert.True(brain.IsBlending);
        float tAtInterrupt = 0.5f;
        float easedAtInterrupt = ease.Evaluate(tAtInterrupt);
        Vector3 expectedInterruptPos = Vector3.Lerp(a, b, easedAtInterrupt);
        Assert.Equal(expectedInterruptPos.X, lastPos.X, 4);
        Assert.Equal(expectedInterruptPos.Y, lastPos.Y, 4);
        Assert.Equal(expectedInterruptPos.Z, lastPos.Z, 4);

        Vector3 stateAtInterrupt = lastPos;

        // Interrupt: C wins. The first post-interrupt frame must begin blending FROM
        // the exact interrupted value (continuity), i.e. one dt's worth of easing
        // toward C starting at stateAtInterrupt.
        CameraState3D afterInterrupt = brain.Resolve(withC, dt);
        // ActiveCamera is the winning entity (C's entity is 3), not its priority.
        Assert.Equal(new Entity(3UL), brain.ActiveCamera);

        float tFirst = dt / duration; // 0.1
        float easedFirst = ease.Evaluate(tFirst);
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
        Assert.True(interruptStep <= popBound, $"interrupt step {interruptStep} exceeded pop bound {popBound}");

        lastPos = afterInterrupt.Position;
        float elapsed = dt;
        for (int i = 0; i < 20; i++)
        {
            CameraState3D s = brain.Resolve(withC, dt);
            elapsed += dt;

            float tNow = MathF.Min(elapsed / duration, 1f);
            float easedNow = ease.Evaluate(tNow);
            Vector3 analytic = Vector3.Lerp(stateAtInterrupt, c, easedNow);
            Assert.Equal(analytic.X, s.Position.X, 4);
            Assert.Equal(analytic.Y, s.Position.Y, 4);
            Assert.Equal(analytic.Z, s.Position.Z, 4);

            float delta = (s.Position - lastPos).Length();
            Assert.True(delta <= popBound, $"frame {i}: delta {delta} exceeded pop bound {popBound}");
            lastPos = s.Position;
        }

        // Blend resolves to C.
        Assert.Equal(c.X, lastPos.X, 3);
        Assert.Equal(c.Y, lastPos.Y, 3);
        Assert.False(brain.IsBlending);
    }

    // Same live VCam that merely MOVES must not restart the blend every frame. Before
    // the fix each frame issued a fresh SetTarget, so the brain was stuck in a perpetual
    // catch-up blend and the camera lagged the VCam. Now the same live VCam is retargeted:
    // the output tracks its latest pose exactly and the brain never enters a blend.
    [Fact]
    public void Resolve_SameLiveVCamMoving_TracksExactly_NeverPerpetuallyBlends()
    {
        const float dt = 0.1f;
        var brain = MakeBrain(1.0f);

        // Frame 0: first activation snaps to the VCam (no blend from a stale default).
        CameraState3D s0 = brain.Resolve(new List<CameraCandidate3D> { Candidate(10, 1, new Vector3(0, 0, 0)) }, dt);
        Assert.Equal(0f, s0.Position.X);
        Assert.False(brain.IsBlending);

        // The SAME VCam (entity 1) steps forward every frame for well past the blend
        // duration: output == pose, ActiveCamera stable, never blending.
        for (int i = 1; i <= 30; i++)
        {
            CameraState3D s = brain.Resolve(new List<CameraCandidate3D> { Candidate(10, 1, new Vector3(i, 0, 0)) }, dt);
            Assert.Equal(new Entity(1UL), brain.ActiveCamera);
            Assert.False(brain.IsBlending);
            Assert.Equal((float)i, s.Position.X, 4);
        }
    }

    // A genuine VCam identity change must still begin a blend (the fix only suppresses
    // the restart for the SAME live VCam, it must not suppress real handovers).
    [Fact]
    public void Resolve_DifferentVCam_StillBlends()
    {
        const float dt = 0.1f;
        var brain = MakeBrain(1.0f);

        brain.Resolve(new List<CameraCandidate3D> { Candidate(10, 1, new Vector3(0, 0, 0)) }, dt);
        Assert.False(brain.IsBlending);

        // A higher-priority VCam (different entity) takes over: a blend begins.
        CameraState3D s = brain.Resolve(
            new List<CameraCandidate3D>
            {
                Candidate(10, 1, new Vector3(0, 0, 0)),
                Candidate(20, 2, new Vector3(100, 0, 0)),
            },
            dt
        );
        Assert.Equal(new Entity(2UL), brain.ActiveCamera);
        Assert.True(brain.IsBlending);
        Assert.True(s.Position.X < 100f); // mid-blend, not snapped
    }

    [Fact]
    public void ResolveAndWrite_OvershootingEases_SaturateLensWhenWritingNativeCamera3D()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "3D camera brain overshoot",
                "acacia_script_harness_install",
                "acacia_script_harness_uninstall",
                "acacia_script_harness_add_component",
                "acacia_node_create_with_dimension",
                "acacia_camera3d_get",
                "acacia_camera3d_set"
            )
        )
            return;

        float minPositive = BitConverter.UInt32BitsToSingle(0x0080_0000u);
        float maxFov = MathF.BitDecrement(MathF.PI);
        CameraLens lensA = new()
        {
            FieldOfView = 0.15f,
            NearClip = 0.1f,
            FarClip = 10f,
            SensorHeight = 1f,
            Aperture = 0.5f,
            FocusDistance = 0.2f,
            BladeCount = 5,
            BladeRotation = 0f,
        };
        CameraLens lensB = new()
        {
            FieldOfView = 3.05f,
            NearClip = 9.5f,
            FarClip = 10f,
            SensorHeight = 70f,
            Aperture = 32f,
            FocusDistance = 100f,
            BladeCount = 7,
            BladeRotation = 45f,
        };
        Ease[] eases = [Ease.InBack, Ease.OutBack, Ease.InElastic, Ease.OutElastic];
        const float dt = 1f / 30f;

        foreach (Ease ease in eases)
        {
            using var harness = new ScriptHarness();

            Node brainNode = World.CreateNode(NodeDimension.D3);
            Camera3D camera = harness.AddComponent<Camera3D>(brainNode);
            CameraBrain3D brain = MakeBrain(1.0f, ease);

            Node vcamANode = World.CreateNode(NodeDimension.D3);
            var vcamA = DetachedScripts.Create<VirtualCamera3D>(vcamANode.Entity.Bits);
            vcamA.Transform3D = Transform3D.For(vcamANode.Entity);
            vcamA.OutputChannel = CameraChannel.Default;
            vcamA.Priority = 10;
            vcamA.Dutch = 0f;
            vcamA.Lens = lensA;

            Node vcamBNode = World.CreateNode(NodeDimension.D3);
            var vcamB = DetachedScripts.Create<VirtualCamera3D>(vcamBNode.Entity.Bits);
            vcamB.Transform3D = Transform3D.For(vcamBNode.Entity);
            vcamB.OutputChannel = CameraChannel.Default;
            vcamB.Priority = 20;
            vcamB.Dutch = 15f;
            vcamB.Lens = lensB;

            CameraCandidate3D candA = new(vcamA.Priority, vcamA.Entity, vcamA.Evaluate());
            CameraCandidate3D candB = new(vcamB.Priority, vcamB.Entity, vcamB.Evaluate());

            CameraState3D first = brain.Resolve([candA], dt);
            CameraBrain3D.WriteToCamera(camera.Entity, first);
            Assert.Equal(lensA, camera.Lens);

            bool hitFovFloor = false;
            bool hitFovCeiling = false;
            for (int frame = 0; frame < 35; frame++)
            {
                CameraState3D output = brain.Resolve([candA, candB], dt);
                CameraBrain3D.WriteToCamera(camera.Entity, output);
                CameraLens live = camera.Lens;
                live.Validate("live");
                if (live.FieldOfView == minPositive)
                    hitFovFloor = true;
                if (live.FieldOfView == maxFov)
                    hitFovCeiling = true;
            }

            if (ease == Ease.InBack || ease == Ease.InElastic)
                Assert.True(hitFovFloor, $"{ease} should saturate at the lower field-of-view limit");
            if (ease == Ease.OutBack || ease == Ease.OutElastic)
                Assert.True(hitFovCeiling, $"{ease} should saturate at the upper field-of-view limit");
            Assert.Equal(lensB, camera.Lens);
        }
    }
}
