using System.Numerics;
using Acacia.Engine.Timeline;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Tests for the binder layer: typed clip subclasses, the <see cref="TimelineRegistry"/>
/// lookup, and the player's resolution + clip-lifecycle dispatch. Concrete generated binders
/// (TransformPositionBinder, ActivationBinder, etc.) touch the engine's Node/Transform FFI
/// and are covered by integration tests; here we use a mock binder so we can assert
/// dispatch order and arguments without standing up a live engine.
/// </summary>
public class TimelineBinderTests
{
    private sealed class RecordingBinder : ITrackBinder
    {
        public List<(string Kind, TimelineClip Clip, float Local, float Norm)> Calls { get; } = new();

        public void Evaluate(EntityRef entity, TimelineClip clip, float localTime, float normalizedTime)
            => Calls.Add(("Evaluate", clip, localTime, normalizedTime));

        public void OnClipEnter(EntityRef entity, TimelineClip clip)
            => Calls.Add(("Enter", clip, 0f, 0f));

        public void OnClipExit(EntityRef entity, TimelineClip clip)
            => Calls.Add(("Exit", clip, 0f, 0f));
    }

    // ---------------------------------------------------------------------
    // Typed clip subclasses
    // ---------------------------------------------------------------------

    [Fact]
    public void TimelineCurveClip_StoresProvidedCurveAndTiming()
    {
        var curve = new AnimationCurve<float>(
            new[] { new Keyframe<float>(0f, 1f), new Keyframe<float>(2f, 5f) },
            InterpolationMode.Linear);
        var clip = new TimelineCurveClip<float>(startTime: 1f, duration: 2f, curve);

        Assert.Equal(1f, clip.StartTime);
        Assert.Equal(2f, clip.Duration);
        Assert.Same(curve, clip.Curve);
    }

    [Fact]
    public void TimelineActivationClip_DefaultActiveWhenInClipIsTrue()
    {
        var clip = new TimelineActivationClip(0f, 3f);
        Assert.True(clip.ActiveWhenInClip);
        clip.ActiveWhenInClip = false;
        Assert.False(clip.ActiveWhenInClip);
    }

    [Fact]
    public void TimelineMethodCallClip_ForcesZeroDurationAndRequiresIdentifiers()
    {
        var clip = new TimelineMethodCallClip(startTime: 2f, "LevelEvents", "OnExplosion");
        Assert.Equal(2f, clip.StartTime);
        Assert.Equal(0f, clip.Duration);
        Assert.Equal("LevelEvents", clip.ComponentTypeName);
        Assert.Equal("OnExplosion", clip.MethodName);

        Assert.Throws<ArgumentException>(() => new TimelineMethodCallClip(0f, "", "Foo"));
        Assert.Throws<ArgumentException>(() => new TimelineMethodCallClip(0f, "C", ""));
    }

    // ---------------------------------------------------------------------
    // TimelineRegistry
    // ---------------------------------------------------------------------

    [Fact]
    public void Registry_RegistersAndCreatesFreshInstancesPerLookup()
    {
        TimelineRegistry.Reset();
        var id = new TrackTypeId(42);
        TimelineRegistry.Register<RecordingBinder>(id);

        Assert.True(TimelineRegistry.IsRegistered(id));
        Assert.True(TimelineRegistry.TryCreate(id, out var b1));
        Assert.True(TimelineRegistry.TryCreate(id, out var b2));
        Assert.NotNull(b1);
        Assert.NotNull(b2);
        Assert.NotSame(b1, b2); // distinct instances so per-track state cannot leak
    }

    [Fact]
    public void Registry_UnboundId_IsRejectedOnRegisterAndTryCreate()
    {
        TimelineRegistry.Reset();
        Assert.Throws<ArgumentException>(() =>
            TimelineRegistry.Register<RecordingBinder>(TrackTypeId.Unbound));
        Assert.False(TimelineRegistry.TryCreate(TrackTypeId.Unbound, out _));
    }

    [Fact]
    public void Registry_Reset_ClearsAllRegistrations()
    {
        TimelineRegistry.Reset();
        TimelineRegistry.Register<RecordingBinder>(new TrackTypeId(1));
        TimelineRegistry.Register<RecordingBinder>(new TrackTypeId(2));
        TimelineRegistry.Reset();
        Assert.False(TimelineRegistry.IsRegistered(new TrackTypeId(1)));
        Assert.False(TimelineRegistry.IsRegistered(new TrackTypeId(2)));
    }

    [Fact]
    public void Registry_NamedCustomTrackType_ResolvesTrackTypeId()
    {
        TimelineRegistry.Reset();
        var id = new TrackTypeId(77);
        TimelineRegistry.Register<RecordingBinder>("CustomTrack", id);

        Assert.True(TimelineRegistry.TryResolveTrackType("CustomTrack", out var resolved));
        Assert.Equal(id, resolved);
    }

    // ---------------------------------------------------------------------
    // Player <-> Registry resolution
    // ---------------------------------------------------------------------

    [Fact]
    public void Player_AssigningTimeline_ResolvesBindersFromRegistry()
    {
        TimelineRegistry.Reset();
        var id = new TrackTypeId(99);
        TimelineRegistry.Register<RecordingBinder>(id);

        var track = new TimelineTrack("Move", id, ".");
        track.AddClip(new TimelineCurveClip<float>(0f, 2f,
            new AnimationCurve<float>(new[] { new Keyframe<float>(0f, 0f) }, InterpolationMode.Linear)));

        var asset = new TimelineAsset(2f, new[] { track });

        var player = new TimelinePlayer();
        Assert.Null(track.Binder);

        player.Timeline = asset;
        Assert.NotNull(track.Binder);
        Assert.IsType<RecordingBinder>(track.Binder);
    }

    [Fact]
    public void Player_UnregisteredTypeId_LeavesBinderNull()
    {
        TimelineRegistry.Reset();
        var track = new TimelineTrack("X", new TrackTypeId(7), ".");
        var asset = new TimelineAsset(1f, new[] { track });
        var player = new TimelinePlayer { Timeline = asset };
        Assert.Null(track.Binder);
    }

    // ---------------------------------------------------------------------
    // Clip lifecycle crossings
    // ---------------------------------------------------------------------

    [Fact]
    public void Player_AdvancingIntoClip_FiresOnClipEnterOnce()
    {
        TimelineRegistry.Reset();
        var id = new TrackTypeId(11);
        TimelineRegistry.Register<RecordingBinder>(id);

        var track = new TimelineTrack("Activation", id, ".");
        var clip = new TimelineActivationClip(1f, 2f);
        track.AddClip(clip);

        var player = new TimelinePlayer { Timeline = new TimelineAsset(5f, new[] { track }) };
        var binder = (RecordingBinder)track.Binder!;

        player.Play();
        player.Tick(1.5f);  // crosses StartTime=1
        Assert.Equal(("Enter", clip, 0f, 0f), binder.Calls[0]);

        player.Tick(0.5f);  // still inside, no new enter
        Assert.Single(binder.Calls, c => c.Kind == "Enter");
    }

    [Fact]
    public void Player_ClipStartingAtZero_FiresOnClipEnterOnFirstTick()
    {
        TimelineRegistry.Reset();
        var id = new TrackTypeId(111);
        TimelineRegistry.Register<RecordingBinder>(id);

        var track = new TimelineTrack("Activation", id, ".");
        var clip = new TimelineActivationClip(0f, 2f);
        track.AddClip(clip);

        var player = new TimelinePlayer { Timeline = new TimelineAsset(5f, new[] { track }) };
        var binder = (RecordingBinder)track.Binder!;

        player.Play();
        player.Tick(0.25f);

        Assert.Single(binder.Calls, c => c.Kind == "Enter");
    }

    [Fact]
    public void Player_LoopLargeDelta_FiresLifecycleForEachForwardPass()
    {
        TimelineRegistry.Reset();
        var id = new TrackTypeId(112);
        TimelineRegistry.Register<RecordingBinder>(id);

        var track = new TimelineTrack("Activation", id, ".");
        var clip = new TimelineActivationClip(0.5f, 1f);
        track.AddClip(clip);

        var player = new TimelinePlayer
        {
            Timeline = new TimelineAsset(2f, new[] { track }),
            WrapMode = WrapMode.Loop,
        };
        var binder = (RecordingBinder)track.Binder!;

        player.Play();
        player.Tick(5.1f);

        Assert.Equal(3, binder.Calls.Count(c => c.Kind == "Enter"));
        Assert.Equal(2, binder.Calls.Count(c => c.Kind == "Exit"));
    }

    [Fact]
    public void Player_AdvancingPastClipEnd_FiresOnClipExit()
    {
        TimelineRegistry.Reset();
        var id = new TrackTypeId(12);
        TimelineRegistry.Register<RecordingBinder>(id);

        var track = new TimelineTrack("Activation", id, ".");
        var clip = new TimelineActivationClip(1f, 2f);  // [1, 3)
        track.AddClip(clip);

        var player = new TimelinePlayer { Timeline = new TimelineAsset(5f, new[] { track }) };
        var binder = (RecordingBinder)track.Binder!;

        player.Play();
        player.Tick(4f);  // crosses both StartTime=1 and EndTime=3
        Assert.Contains(binder.Calls, c => c.Kind == "Enter");
        Assert.Contains(binder.Calls, c => c.Kind == "Exit");
    }

    [Fact]
    public void Player_InsideClip_CallsEvaluateWithLocalTime()
    {
        TimelineRegistry.Reset();
        var id = new TrackTypeId(13);
        TimelineRegistry.Register<RecordingBinder>(id);

        var track = new TimelineTrack("Value", id, ".");
        var clip = new TimelineCurveClip<float>(0f, 4f,
            new AnimationCurve<float>(new[] { new Keyframe<float>(0f, 0f) }, InterpolationMode.Linear));
        track.AddClip(clip);

        var player = new TimelinePlayer { Timeline = new TimelineAsset(4f, new[] { track }) };
        var binder = (RecordingBinder)track.Binder!;

        player.Play();
        player.Tick(2f);
        Assert.Contains(binder.Calls, c => c.Kind == "Evaluate" && c.Local == 2f && c.Norm == 0.5f);
    }

    [Fact]
    public void Player_MutedTrack_SkipsAllBinderDispatch()
    {
        TimelineRegistry.Reset();
        var id = new TrackTypeId(14);
        TimelineRegistry.Register<RecordingBinder>(id);

        var track = new TimelineTrack("Value", id, ".");
        track.AddClip(new TimelineActivationClip(0f, 2f));

        var player = new TimelinePlayer { Timeline = new TimelineAsset(4f, new[] { track }) };
        var binder = (RecordingBinder)track.Binder!;
        track.Muted = true;

        player.Play();
        player.Tick(3f);
        Assert.Empty(binder.Calls);
    }

    [Fact]
    public void Player_UnresolvedTargetPath_SkipsBinderDispatch()
    {
        TimelineRegistry.Reset();
        var id = new TrackTypeId(15);
        TimelineRegistry.Register<RecordingBinder>(id);

        var track = new TimelineTrack("Activation", id, "MissingChild");
        track.AddClip(new TimelineActivationClip(0f, 2f));

        var player = new TimelinePlayer { Timeline = new TimelineAsset(4f, new[] { track }) };
        var binder = (RecordingBinder)track.Binder!;

        player.Play();
        player.Tick(1f);

        Assert.Empty(binder.Calls);
    }

    // ---------------------------------------------------------------------
    // Sampler integrates with typed curve clips
    // ---------------------------------------------------------------------

    [Fact]
    public void Sampler_SamplingThroughCurveClip_ProducesExpectedValue()
    {
        // End-to-end: typed clip + sampler + AnimationCurve produce the linearly interpolated value.
        var curve = new AnimationCurve<Vector3>(
            new[]
            {
                new Keyframe<Vector3>(0f, Vector3.Zero),
                new Keyframe<Vector3>(2f, new Vector3(2f, 4f, 6f)),
            },
            InterpolationMode.Linear);
        var clip = new TimelineCurveClip<Vector3>(startTime: 1f, duration: 2f, curve);

        float local = TimelineSampler.ClipLocalTime(clip, 2f);
        Assert.Equal(1f, local);

        var sampled = clip.Curve.Sample(local);
        Assert.Equal(1f, sampled.X, 1e-5f);
        Assert.Equal(2f, sampled.Y, 1e-5f);
        Assert.Equal(3f, sampled.Z, 1e-5f);
    }
}
