using System.Globalization;
using System.Numerics;
using Acacia.Engine.Animation;
using Acacia.Engine.Timeline;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Regression snapshots called for in spec section 14: deterministic per-frame traces over
/// a small set of reference timelines. The expected output is computed analytically (not
/// captured from a prior run) so the test files themselves document the desired behavior.
/// Any divergence -- sampler math, clip-blend weighting, wrap handling -- shows up here as a
/// pinpointed difference.
/// </summary>
public class TimelineSnapshotTests
{
    private const float Tol = 1e-3f;
    private static readonly CultureInfo Inv = CultureInfo.InvariantCulture;

    // Track type ids; isolated from production ids by using uint.MaxValue-N pattern.
    private static readonly TrackTypeId PosId = new(uint.MaxValue - 1);
    private static readonly TrackTypeId ActId = new(uint.MaxValue - 2);

    private sealed class CaptureVec3Binder : ITrackBinder<Vector3>
    {
        public readonly List<Vector3> Applies = new();
        public string PropertyPath { get; }
        public CaptureVec3Binder(string propertyPath) { PropertyPath = propertyPath; }
        public void Evaluate(EntityRef _, TimelineClip __, float ___, float ____) { }
        public void Apply(EntityRef _, Vector3 value) => Applies.Add(value);
    }

    private sealed class CaptureLifecycleBinder : ITrackBinder
    {
        public readonly List<(int Frame, string Kind, float StartTime)> Calls = new();
        public int CurrentFrame;
        public void Evaluate(EntityRef _, TimelineClip __, float ___, float ____) { }
        public void OnClipEnter(EntityRef _, TimelineClip clip) =>
            Calls.Add((CurrentFrame, "Enter", clip.StartTime));
        public void OnClipExit(EntityRef _, TimelineClip clip) =>
            Calls.Add((CurrentFrame, "Exit", clip.StartTime));
    }

    // ---------------------------------------------------------------------
    // Snapshot 1: three tracks, ten clips total, 120 frames at exact-float dt
    // ---------------------------------------------------------------------
    //
    // Spec section 14 calls for 120 frames at 60 Hz (dt = 1/60). Using 1/60 introduces
    // accumulated float drift that obscures regressions. We run an equivalent 120 frames at
    // dt = 1/64 which is exact in IEEE 754 -- the snapshot still exercises the same code
    // paths and stays deterministic frame-for-frame.

    [Fact]
    public void Snapshot_ThreeTrackTimeline_120FramesAtExactDt_MatchesExpectedAppliesAndLifecycle()
    {
        TimelineBlendCoordinator.ResetForTests();
        TimelineRegistry.Reset();
        var posBinder = new CaptureVec3Binder("snapshot.pos");
        var actBinder = new CaptureLifecycleBinder();
        TimelineRegistry.Register(PosId, () => posBinder);
        TimelineRegistry.Register(ActId, () => actBinder);

        // -- Track A: Vec3 position, 3 clips back-to-back covering [0, 1.875]
        // Each clip uses a constant curve so the per-frame Apply is the curve's constant.
        var posTrack = Track("Pos", PosId);
        posTrack.AddClip(MakeConstantVec3Clip(0f, 0.625f, new Vector3(1f, 0f, 0f)));
        posTrack.AddClip(MakeConstantVec3Clip(0.625f, 0.625f, new Vector3(2f, 0f, 0f)));
        posTrack.AddClip(MakeConstantVec3Clip(1.25f, 0.625f, new Vector3(3f, 0f, 0f)));

        // -- Track B: Vec3 position on a different track type id (own blend pool), 4 clips
        // covering [0, 1.5] with gaps so the second blend pool fires only intermittently.
        var altId = new TrackTypeId(uint.MaxValue - 3);
        var altBinder = new CaptureVec3Binder("snapshot.alt");
        TimelineRegistry.Register(altId, () => altBinder);
        var altTrack = Track("Alt", altId);
        altTrack.AddClip(MakeConstantVec3Clip(0f, 0.25f, new Vector3(0f, 1f, 0f)));
        altTrack.AddClip(MakeConstantVec3Clip(0.5f, 0.25f, new Vector3(0f, 2f, 0f)));
        altTrack.AddClip(MakeConstantVec3Clip(1.0f, 0.25f, new Vector3(0f, 3f, 0f)));
        altTrack.AddClip(MakeConstantVec3Clip(1.5f, 0.25f, new Vector3(0f, 4f, 0f)));

        // -- Track C: Activation with 3 clips. Tests OnClipEnter/Exit lifecycle.
        var actTrack = Track("Toggle", ActId);
        actTrack.AddClip(ActivationClip("toggle-a", 0.125f, 0.25f));
        actTrack.AddClip(ActivationClip("toggle-b", 0.75f, 0.5f));
        actTrack.AddClip(ActivationClip("toggle-c", 1.5f, 0.25f));

        var asset = Asset(2f, new[] { posTrack, altTrack, actTrack });
        var player = TimelineTestPlayers.Create();
        player.SetTimeline(asset, RootBindings());

        const int totalFrames = 120;
        const float dt = 1f / 64f;  // exact in float
        player.Play();
        for (int frame = 0; frame < totalFrames; frame++)
        {
            actBinder.CurrentFrame = frame;
            player.Tick(dt);
            player.LateUpdate();
        }

        // Pos track: each frame either falls inside one of the three clips (Apply fires once
        // per frame with the clip's constant value) or in a gap (no Apply). With 3 clips
        // covering [0, 1.875], frames whose end-of-tick time is < 1.875 hit the clip; frames
        // 121+ would be past the asset duration. dt=1/64 means 120 frames = 1.875 seconds
        // exactly -- the last frame's end time equals the last clip's end which is exclusive,
        // so its sample is empty. We expect 119 Applies.
        Assert.Equal(119, posBinder.Applies.Count);

        // Spot-check a few frame values. Frame 0 ends at t=1/64 -> clip 0 -> (1,0,0).
        Assert.Equal(new Vector3(1f, 0f, 0f), posBinder.Applies[0]);
        // Frame 40 ends at t=41/64 ~= 0.640625 -> clip 1 -> (2,0,0).
        Assert.Equal(new Vector3(2f, 0f, 0f), posBinder.Applies[40]);
        // Frame 100 ends at t=101/64 ~= 1.578125 -> clip 2 -> (3,0,0).
        Assert.Equal(new Vector3(3f, 0f, 0f), posBinder.Applies[100]);

        // Alt track: each of its 4 clips covers 0.25s. With dt = 1/64 and end-exclusive
        // semantics, the first clip (start 0) loses its tick-16 firing (curr = 0.25 = end);
        // each subsequent clip starts on a tick whose curr equals start exactly and gets the
        // full 16 fires. So 15 + 16 + 16 + 16 = 63 total Applies, not 64.
        Assert.Equal(63, altBinder.Applies.Count);
        Assert.Equal(new Vector3(0f, 1f, 0f), altBinder.Applies[0]);
        Assert.Equal(new Vector3(0f, 4f, 0f), altBinder.Applies[^1]);

        // Activation: 3 clips => 3 Enters and 3 Exits.
        Assert.Equal(3, actBinder.Calls.Count(c => c.Kind == "Enter"));
        Assert.Equal(3, actBinder.Calls.Count(c => c.Kind == "Exit"));
        // Enters fire in clip-start order.
        var enters = actBinder.Calls.Where(c => c.Kind == "Enter").Select(c => c.StartTime).ToArray();
        Assert.Equal(new[] { 0.125f, 0.75f, 1.5f }, enters);
    }

    // ---------------------------------------------------------------------
    // Snapshot 2: crossfade timeline, 2 tracks * 2 overlapping clips, 60 frames
    // ---------------------------------------------------------------------

    [Fact]
    public void Snapshot_CrossfadeTimeline_2Tracks_4OverlappingClips_60Frames_BlendsAsExpected()
    {
        TimelineBlendCoordinator.ResetForTests();
        TimelineRegistry.Reset();
        var trackAId = new TrackTypeId(uint.MaxValue - 10);
        var trackBId = new TrackTypeId(uint.MaxValue - 11);
        var binderA = new CaptureVec3Binder("crossfade.trackA");
        var binderB = new CaptureVec3Binder("crossfade.trackB");
        TimelineRegistry.Register(trackAId, () => binderA);
        TimelineRegistry.Register(trackBId, () => binderB);

        // -- Track A: 2 clips overlapping in [0.25, 0.75]
        var trackA = Track("A", trackAId);
        var aClip1 = MakeConstantVec3Clip(0f, 0.75f, new Vector3(0f, 0f, 0f));
        aClip1.BlendOutDuration = 0.5f;        // ramps 1 -> 0 over [0.25, 0.75]
        aClip1.BlendOutCurve = Tweening.Ease.Linear;
        var aClip2 = MakeConstantVec3Clip(0.25f, 0.75f, new Vector3(10f, 0f, 0f));
        aClip2.BlendInDuration = 0.5f;          // ramps 0 -> 1 over [0.25, 0.75]
        aClip2.BlendInCurve = Tweening.Ease.Linear;
        trackA.AddClip(aClip1);
        trackA.AddClip(aClip2);

        // -- Track B: same shape, different values; blended independently from Track A.
        var trackB = Track("B", trackBId);
        var bClip1 = MakeConstantVec3Clip(0f, 0.75f, new Vector3(0f, 0f, 0f));
        bClip1.BlendOutDuration = 0.5f;
        bClip1.BlendOutCurve = Tweening.Ease.Linear;
        var bClip2 = MakeConstantVec3Clip(0.25f, 0.75f, new Vector3(0f, 0f, 20f));
        bClip2.BlendInDuration = 0.5f;
        bClip2.BlendInCurve = Tweening.Ease.Linear;
        trackB.AddClip(bClip1);
        trackB.AddClip(bClip2);

        var asset = Asset(1f, new[] { trackA, trackB });
        var player = TimelineTestPlayers.Create();
        player.SetTimeline(asset, RootBindings());

        const int totalFrames = 60;
        const float dt = 1f / 64f;
        player.Play();
        for (int frame = 0; frame < totalFrames; frame++)
        {
            player.Tick(dt);
            player.LateUpdate();
        }

        // Sanity: exactly one Apply per frame on each binder (one pool per (entity, typeId)).
        Assert.Equal(60, binderA.Applies.Count);
        Assert.Equal(60, binderB.Applies.Count);

        // Both tracks contribute one Apply per frame whenever at least one clip is active.
        // Frame 0 ends at t = 1/64 ~= 0.0156. Only clip1 is active. Weight(clip1) = 1 (no
        // ramps applied yet because intoClip < BlendOutDuration starts at t = 0.25). Value
        // is (0,0,0).
        Assert.Equal(new Vector3(0f, 0f, 0f), binderA.Applies[0]);
        Assert.Equal(new Vector3(0f, 0f, 0f), binderB.Applies[0]);

        // Halfway through the overlap window [0.25, 0.75], i.e. t = 0.5:
        // weight(clip1) = (0.75 - 0.5) / 0.5 = 0.5
        // weight(clip2) = (0.5 - 0.25) / 0.5 = 0.5
        // Track A blend: (0*0.5 + 10*0.5) / 1.0 = 5.0
        // Track B blend: (0*0.5 + 20*0.5) / 1.0 = 10.0 on Z.
        // Frame 31 ends at t = 32/64 = 0.5 exactly.
        int midFrame = 31;
        Assert.Equal(5f, binderA.Applies[midFrame].X, Tol);
        Assert.Equal(10f, binderB.Applies[midFrame].Z, Tol);
    }

    // ---------------------------------------------------------------------
    // Helpers
    // ---------------------------------------------------------------------

    private static TimelineCurveClip<Vector3> MakeConstantVec3Clip(
        float startTime, float duration, Vector3 value)
    {
        var curve = new AnimationCurve<Vector3>(
            new[]
            {
                new Keyframe<Vector3>(0f, value),
                new Keyframe<Vector3>(duration, value),
            },
            InterpolationMode.Linear);
        return CurveClip($"vec3-{startTime.ToString(Inv)}-{duration.ToString(Inv)}", startTime, duration, curve);
    }
}
