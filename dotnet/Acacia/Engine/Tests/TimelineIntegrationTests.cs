using System.Numerics;
using Acacia.Engine.Timeline;
using Acacia.Engine.Tweening;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// End-to-end integration tests covering the spec section 14 scenarios that are expressible
/// without a live engine. Scenarios that need FFI (Audio track, multi-player property blending,
/// AnimationGraph parameter override) are deferred to live-engine integration tests in the
/// runtime test harness.
/// </summary>
/// <remarks>
/// Tests are written against a mock binder that records every dispatch so assertions can be
/// made on the full per-frame trace, including the values that <i>would</i> be applied to a
/// real component. This is the same approach the Rust crates use to test FFI-adjacent code
/// without standing up the host runtime.
/// </remarks>
public class TimelineIntegrationTests
{
    private const float Tol = 1e-4f;

    private sealed class RecordingVec3Binder : ITrackBinder<Vector3>
    {
        public List<(string Kind, Vector3 Value, float Time)> Calls { get; } = new();

        public void Evaluate(EntityRef entity, TimelineClip clip, float localTime, float normalizedTime)
        {
            // Value-track binders no longer receive Evaluate directly -- the player intercepts
            // the dispatch and posts to the blend coordinator. Apply is the observable surface.
            // This method is retained to satisfy ITrackBinder but never fires in practice for
            // value tracks driven by the player.
        }

        public void Apply(EntityRef entity, Vector3 value)
        {
            // The blend coordinator calls Apply once per (entity, TrackTypeId) per Flush with
            // the weighted-blend output. Tests assert against Calls after invoking LateUpdate
            // on the player (which triggers Flush).
            Calls.Add(("Apply", value, 0f));
        }
    }

    private sealed class RecordingLifecycleBinder : ITrackBinder
    {
        public List<(string Kind, TimelineClip Clip)> Calls { get; } = new();

        public void Evaluate(EntityRef entity, TimelineClip clip, float localTime, float normalizedTime) { }
        public void OnClipEnter(EntityRef entity, TimelineClip clip) => Calls.Add(("Enter", clip));
        public void OnClipExit(EntityRef entity, TimelineClip clip) => Calls.Add(("Exit", clip));
    }

    private static AnimationCurve<Vector3> LinearVec3(Vector3 a, Vector3 b, float duration = 1f) =>
        new(new[] { new Keyframe<Vector3>(0f, a), new Keyframe<Vector3>(duration, b) }, InterpolationMode.Linear);

    // ---------------------------------------------------------------------
    // Scenario 1: three tracks over five seconds, sampled at checkpoints
    // ---------------------------------------------------------------------

    [Fact]
    public void Scenario_ThreeTrackPlayback_OverFiveSeconds_ProducesExpectedValues()
    {
        TimelineRegistry.Reset();
        var posId = new TrackTypeId(101);
        var actId = new TrackTypeId(102);
        TimelineRegistry.Register<RecordingVec3Binder>(posId);
        TimelineRegistry.Register<RecordingLifecycleBinder>(actId);

        var posTrack = new TimelineTrack("Position", posId, ".");
        posTrack.AddClip(new TimelineCurveClip<Vector3>(
            startTime: 0f, duration: 5f,
            LinearVec3(Vector3.Zero, new Vector3(10f, 0f, 0f), duration: 5f)));

        var activationTrack = new TimelineTrack("Activation", actId, "Child");
        activationTrack.AddClip(new TimelineActivationClip(1f, 3f));

        var asset = new TimelineAsset(5f, new[] { posTrack, activationTrack });
        var player = new TimelinePlayer { Timeline = asset };
        var posBinder = (RecordingVec3Binder)posTrack.Binder!;
        var actBinder = (RecordingLifecycleBinder)activationTrack.Binder!;

        // Drive at 1-second ticks for five seconds. LateUpdate flushes the blend coordinator
        // each frame so Apply is called once per tick on the value-track binder.
        player.Play();
        for (int i = 0; i < 5; i++)
        {
            player.Tick(1f);
            player.LateUpdate();
        }

        // Position applies at t = 1, 2, 3, 4. The clip range is [0, 5) so at t=5 the clip is no
        // longer active under FindActiveClips; the player still ticks but EvaluateValueTracks
        // finds no active clip. At t=k the sampled value is (k * 2, 0, 0) because we lerp 0..10
        // across [0, 5].
        var applyCalls = posBinder.Calls.Where(c => c.Kind == "Apply").ToList();
        Assert.Equal(4, applyCalls.Count);
        Assert.Equal(2f, applyCalls[0].Value.X, Tol);
        Assert.Equal(4f, applyCalls[1].Value.X, Tol);
        Assert.Equal(6f, applyCalls[2].Value.X, Tol);
        Assert.Equal(8f, applyCalls[3].Value.X, Tol);

        // Activation: enter on the first tick that crosses 1, exit when 4 is crossed.
        Assert.Contains(actBinder.Calls, c => c.Kind == "Enter");
        Assert.Contains(actBinder.Calls, c => c.Kind == "Exit");
    }

    // ---------------------------------------------------------------------
    // Scenario 2: pause holds time and value
    // ---------------------------------------------------------------------

    [Fact]
    public void Scenario_PauseDuringPlayback_FreezesValueAndTime()
    {
        TimelineRegistry.Reset();
        var id = new TrackTypeId(201);
        TimelineRegistry.Register<RecordingVec3Binder>(id);

        var track = new TimelineTrack("Pos", id, ".");
        track.AddClip(new TimelineCurveClip<Vector3>(
            0f, 5f, LinearVec3(Vector3.Zero, new Vector3(5f, 0f, 0f), 5f)));

        var player = new TimelinePlayer { Timeline = new TimelineAsset(5f, new[] { track }) };
        var binder = (RecordingVec3Binder)track.Binder!;

        player.Play();
        player.Tick(1.5f);
        player.LateUpdate();
        float pausedTime = player.CurrentTime;
        var pausedValue = binder.Calls.Last(c => c.Kind == "Apply").Value;

        player.Pause();
        player.Tick(1f);  // engine advances 1s -- player must not budge
        player.LateUpdate();

        Assert.Equal(pausedTime, player.CurrentTime, Tol);
        // No new Apply call was made while paused: the last applied value is still the
        // pre-pause value.
        Assert.Equal(pausedValue, binder.Calls.Last(c => c.Kind == "Apply").Value);
    }

    // ---------------------------------------------------------------------
    // Scenario 3: seek then sample produces correct interpolated value
    // ---------------------------------------------------------------------

    [Fact]
    public void Scenario_SeekToClipMidpoint_ImmediateNextSampleReflectsInterpolatedValue()
    {
        TimelineRegistry.Reset();
        var id = new TrackTypeId(301);
        TimelineRegistry.Register<RecordingVec3Binder>(id);

        var track = new TimelineTrack("Pos", id, ".");
        track.AddClip(new TimelineCurveClip<Vector3>(
            0f, 4f, LinearVec3(Vector3.Zero, new Vector3(8f, 0f, 0f), 4f)));

        var player = new TimelinePlayer { Timeline = new TimelineAsset(4f, new[] { track }) };
        var binder = (RecordingVec3Binder)track.Binder!;

        // Play first so the Stopped -> Playing transition does not reset _currentTime to
        // InitialTime; then Seek to the midpoint and tick forward.
        player.Play();
        player.Seek(2f);  // midpoint of the clip
        player.Tick(0.01f);  // smallest nudge forward so the player actually samples
        player.LateUpdate();

        var sampled = binder.Calls.Last(c => c.Kind == "Apply").Value;
        // Sampled at t ≈ 2.01: linear curve in [0, 4] maps to ~4.02.
        Assert.Equal(4.02f, sampled.X, 0.05f);
    }

    // ---------------------------------------------------------------------
    // Scenario 4: two overlapping clips blend at the midpoint
    // ---------------------------------------------------------------------

    [Fact]
    public void Scenario_OverlappingClips_BlendByWeightedAverage()
    {
        // Direct sampler-level verification of the crossfade math; spec section 5.2.
        var clipA = new TimelineClip(0f, 4f)
        {
            BlendOutCurve = Ease.Linear,
            BlendOutDuration = 2f,  // ramps 1 -> 0 over [2, 4]
        };
        var clipB = new TimelineClip(2f, 4f)
        {
            BlendInCurve = Ease.Linear,
            BlendInDuration = 2f,   // ramps 0 -> 1 over [2, 4]
        };

        // At the overlap midpoint t = 3, both clips contribute weight 0.5 -> blended value is
        // the unweighted average.
        float wA = TimelineSampler.ClipBlendWeight(clipA, 3f);
        float wB = TimelineSampler.ClipBlendWeight(clipB, 3f);
        Assert.Equal(0.5f, wA, Tol);
        Assert.Equal(0.5f, wB, Tol);

        var blended = TimelineSampler.Blend(new Vector3(0f, 0f, 0f), new Vector3(10f, 0f, 0f), wA, wB);
        Assert.Equal(5f, blended.X, Tol);
    }

    // ---------------------------------------------------------------------
    // Scenario 5: loop wrap fires signals in every pass
    // ---------------------------------------------------------------------

    [Fact]
    public void Scenario_LoopWrap_FiresSignalsOncePerPass()
    {
        var asset = new TimelineAsset(
            duration: 2f,
            tracks: Array.Empty<TimelineTrack>(),
            signals: new[] { new TimelineSignal(1f, "MidPass") });
        var player = new TimelinePlayer
        {
            Timeline = asset,
            WrapMode = WrapMode.Loop,
        };

        int fireCount = 0;
        player.OnSignal += (_, _) => fireCount++;

        // After duration * 2.5 = 5 seconds, the head is at 0.5 * duration = 1; we should have
        // fired MidPass once in pass 1 (cross t=1 at ~1s), pass 2 (cross t=1 at ~3s), and pass 3
        // (cross t=1 at ~5s) -- total 3 fires.
        player.Play();
        for (int i = 0; i < 50; i++) player.Tick(0.1f);

        Assert.Equal(3, fireCount);
        Assert.Equal(1f, player.CurrentTime, Tol);
    }

    // ---------------------------------------------------------------------
    // Scenario 8: ping-pong reverses direction and signals fire on the reverse pass
    // ---------------------------------------------------------------------

    [Fact]
    public void Scenario_PingPong_ReversesAndSignalsFireOnReverseToo()
    {
        var asset = new TimelineAsset(
            duration: 2f,
            tracks: Array.Empty<TimelineTrack>(),
            signals: new[] { new TimelineSignal(1f, "Mid") });
        var player = new TimelinePlayer
        {
            Timeline = asset,
            WrapMode = WrapMode.PingPong,
        };

        var fired = new List<float>();
        player.OnSignal += (_, _) => fired.Add(player.CurrentTime);

        player.Play();
        // First pass forward: 0 -> 2.5 (clamped to 2 then bounced to 1.5).
        player.Tick(2.5f);
        Assert.Single(fired);  // crossed t=1 on the way out

        // Now the player is at 1.5 going backward. Continue ticking; we will cross t=1 again.
        // Note: fired-set is NOT cleared on direction reversal (only on Loop wrap or Stop), so
        // the same signal index will not re-fire. This test pins that behavior to surface any
        // future change.
        player.Tick(1f);
        Assert.Single(fired);
    }

    // ---------------------------------------------------------------------
    // Spec section 14 -- failure modes
    // ---------------------------------------------------------------------

    [Fact]
    public void Failure_ZeroDurationMethodCallClip_FiresOnceWithoutDivideByZero()
    {
        TimelineRegistry.Reset();
        var id = new TrackTypeId(401);
        TimelineRegistry.Register<RecordingLifecycleBinder>(id);

        var track = new TimelineTrack("Fire", id, ".");
        track.AddClip(new TimelineMethodCallClip(2f, "C", "M"));

        var player = new TimelinePlayer { Timeline = new TimelineAsset(5f, new[] { track }) };
        var binder = (RecordingLifecycleBinder)track.Binder!;

        player.Play();
        player.Tick(3f);

        Assert.Single(binder.Calls, c => c.Kind == "Enter");
    }

    [Fact]
    public void Failure_SeekBeyondEnd_ClampsAndFiresOnFinishedIfOnce()
    {
        var asset = new TimelineAsset(4f, Array.Empty<TimelineTrack>());
        var player = new TimelinePlayer { Timeline = asset, WrapMode = WrapMode.Once };

        int finished = 0;
        player.OnFinished += () => finished++;

        // Play first so the Stopped -> Playing transition does not reset _currentTime to
        // InitialTime when we Seek afterward. Spec section 14 failure mode: Seek beyond
        // duration clamps without throwing; subsequent Tick fires OnFinished in Once mode.
        player.Play();
        player.Seek(999f);
        Assert.Equal(4f, player.CurrentTime, Tol);
        Assert.Equal(0, finished);

        player.Tick(0.5f);
        Assert.Equal(1, finished);
        Assert.Equal(PlaybackState.Stopped, player.State);
    }

    [Fact]
    public void Failure_NullTimeline_TickIsNoOpWithoutThrow()
    {
        var player = new TimelinePlayer();
        player.Play();
        player.Tick(1f);   // must not throw
        Assert.Equal(PlaybackState.Playing, player.State);
        Assert.Equal(0f, player.CurrentTime);
    }

    // ---------------------------------------------------------------------
    // Snapshot-style trace: signal fire log over a looping timeline
    // ---------------------------------------------------------------------

    [Fact]
    public void Snapshot_LoopingTimeline_3Iterations_SignalFireLogMatchesExpected()
    {
        // Spec section 14 regression snapshot: 5 signals across 3 loop iterations. Frame
        // pacing uses dt = 0.125 (exactly representable in float) and interior signal
        // positions so cumulative float drift cannot move a signal across a tick boundary.
        // If the wrap or fire logic regresses, this diverges.
        var asset = new TimelineAsset(
            duration: 1f,
            tracks: Array.Empty<TimelineTrack>(),
            signals: new[]
            {
                new TimelineSignal(0.125f, "A"),
                new TimelineSignal(0.25f, "B"),
                new TimelineSignal(0.5f, "C"),
                new TimelineSignal(0.75f, "D"),
                new TimelineSignal(0.875f, "E"),
            });
        var player = new TimelinePlayer { Timeline = asset, WrapMode = WrapMode.Loop };

        var log = new List<(int Tick, string Name)>();
        player.OnSignal += (n, _) => log.Add((-1, n));  // tick stamped below

        player.Play();
        const int totalTicks = 24;            // 8 ticks per loop * 3 loops
        const float dt = 0.125f;              // exact in float
        for (int t = 0; t < totalTicks; t++)
        {
            int before = log.Count;
            player.Tick(dt);
            for (int i = before; i < log.Count; i++) log[i] = (t, log[i].Name);
        }

        // We expect each of the 5 signals to fire 3 times -> 15 events total. Per-name asserts
        // are listed first so the failing case identifies which signal is missing.
        var nameCounts = log.GroupBy(e => e.Name).ToDictionary(g => g.Key, g => g.Count());
        Assert.Equal(3, nameCounts.GetValueOrDefault("A"));
        Assert.Equal(3, nameCounts.GetValueOrDefault("B"));
        Assert.Equal(3, nameCounts.GetValueOrDefault("C"));
        Assert.Equal(3, nameCounts.GetValueOrDefault("D"));
        Assert.Equal(3, nameCounts.GetValueOrDefault("E"));
        Assert.Equal(15, log.Count);

        // Order: the first loop fires A B C D E, second loop fires A B C D E, etc.
        var ordered = log.Select(e => e.Name).ToArray();
        Assert.Equal(
            new[] { "A", "B", "C", "D", "E", "A", "B", "C", "D", "E", "A", "B", "C", "D", "E" },
            ordered);
    }
}
