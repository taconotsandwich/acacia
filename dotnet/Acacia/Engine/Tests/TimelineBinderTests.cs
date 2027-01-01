using System.Numerics;
using Acacia.Engine.Animation;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Curves;
using Acacia.Engine.Timeline;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Tests for the binder layer: typed clip subclasses, the <see cref="TimelineRegistry"/>
/// lookup, and the player's resolution + clip-lifecycle dispatch. Concrete generated binders
/// (Transform3DPositionBinder, ActivationBinder, etc.) touch the engine's Node/Transform FFI
/// and are covered by integration tests; here we use a mock binder so we can assert
/// dispatch order and arguments without standing up a live engine.
/// </summary>
public class TimelineBinderTests
{
    private static TimelinePlayer Player(TimelineDefinition asset, LoopMode loopMode = LoopMode.Once)
    {
        var player = TimelineTestPlayers.Create(loopMode: loopMode);
        player.SetTimeline(asset, RootBindings());
        return player;
    }

    private sealed class RecordingBinder : ITrackBinder
    {
        public List<(string Kind, TimelineClip Clip, float Local, float Norm)> Calls { get; } = new();

        public void Evaluate(Entity entity, TimelineClip clip, float localTime, float normalizedTime) =>
            Calls.Add(("Evaluate", clip, localTime, normalizedTime));

        public void OnClipEnter(Entity entity, TimelineClip clip) => Calls.Add(("Enter", clip, 0f, 0f));

        public void OnClipExit(Entity entity, TimelineClip clip) => Calls.Add(("Exit", clip, 0f, 0f));
    }

    private sealed class NoOpMarkerHandler : ITimelineMarkerHandler
    {
        public void OnMarker(TimelineMarkerEvent marker) { }
    }

    private sealed class RecordingTimeControl : ITimelineTimeControl
    {
        public List<string> Calls { get; } = new();
        public List<float> Times { get; } = new();

        public void SetTime(float time)
        {
            Calls.Add("SetTime");
            Times.Add(time);
        }

        public void Play() => Calls.Add("Play");

        public void Pause() => Calls.Add("Pause");

        public void Stop() => Calls.Add("Stop");
    }

    // ---------------------------------------------------------------------
    // Typed clip subclasses
    // ---------------------------------------------------------------------

    [Fact]
    public void TimelineCurveClip_StoresProvidedCurveAndTiming()
    {
        var curve = new Curve<float>(
            new[] { new CurveKey<float>(0f, 1f), new CurveKey<float>(2f, 5f) },
            CurveInterpolation.Linear
        );
        var clip = CurveClip("curve", startTime: 1f, duration: 2f, curve);

        Assert.Equal(new TimelineClipId("curve"), clip.Id);
        Assert.Equal(1f, clip.StartTime);
        Assert.Equal(2f, clip.Duration);
        Assert.Same(curve, clip.Curve);
    }

    [Fact]
    public void TimelineActivationClip_DefaultActiveWhenInClipIsTrue()
    {
        var clip = ActivationClip("active", 0f, 3f);
        Assert.True(clip.ActiveWhenInClip);
        clip.ActiveWhenInClip = false;
        Assert.False(clip.ActiveWhenInClip);
    }

    [Fact]
    public void TimelineMethodCallClip_ForcesZeroDurationAndRequiresIdentifiers()
    {
        var clip = MethodCallClip("call", startTime: 2f, "LevelEvents", "OnExplosion");
        Assert.Equal(2f, clip.StartTime);
        Assert.Equal(0f, clip.Duration);
        Assert.Equal("LevelEvents", clip.ComponentTypeName);
        Assert.Equal("OnExplosion", clip.MethodName);

        Assert.Throws<ArgumentException>(() => MethodCallClip("bad", 0f, "", "Foo"));
        Assert.Throws<ArgumentException>(() => MethodCallClip("bad", 0f, "C", ""));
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
        Assert.Throws<ArgumentException>(() => TimelineRegistry.Register<RecordingBinder>(TrackTypeId.Unbound));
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

    [Fact]
    public void Registry_NamedCustomTrackType_RejectsBuiltInTrackTypeName()
    {
        TimelineRegistry.Reset();
        Assert.Throws<ArgumentException>(() =>
            TimelineRegistry.Register<RecordingBinder>("Transform3DPosition", new TrackTypeId(78))
        );
    }

    [Fact]
    public void Registry_NamedCustomMarkerType_RejectsBuiltInMarkerTypeName()
    {
        TimelineRegistry.Reset();
        Assert.Throws<ArgumentException>(() =>
            TimelineRegistry.RegisterMarker<NoOpMarkerHandler>("Signal", new MarkerTypeId(79))
        );
    }

    [Fact]
    public void Registry_NamedTrackType_RejectsAnIdOwnedByAnotherName()
    {
        TimelineRegistry.Reset();
        var id = new TrackTypeId(80);
        TimelineRegistry.Register<RecordingBinder>("Game.Fade", id);
        TimelineRegistry.Register<RecordingBinder>("Game.Fade", id);

        var taken = Assert.Throws<ArgumentException>(() =>
            TimelineRegistry.Register<RecordingBinder>("Game.Pulse", id)
        );
        var builtIn = Assert.Throws<ArgumentException>(() =>
            TimelineRegistry.Register<RecordingBinder>("Game.Pulse", BuiltinTrackTypeId.Transform3DPosition.AsHandle())
        );

        Assert.Contains("'Game.Fade'", taken.Message);
        Assert.Contains("'Game.Pulse'", taken.Message);
        Assert.Contains("'Transform3DPosition'", builtIn.Message);
        Assert.Contains("'Game.Pulse'", builtIn.Message);
        Assert.False(TimelineRegistry.TryResolveTrackType("Game.Pulse", out _));
    }

    [Fact]
    public void Registry_NamedMarkerType_RejectsAnIdOwnedByAnotherName()
    {
        TimelineRegistry.Reset();
        var id = new MarkerTypeId(81);
        TimelineRegistry.RegisterMarker<NoOpMarkerHandler>("Game.Cue", id);

        var taken = Assert.Throws<ArgumentException>(() =>
            TimelineRegistry.RegisterMarker<NoOpMarkerHandler>("Game.Beat", id)
        );

        Assert.Contains("'Game.Cue'", taken.Message);
        Assert.Contains("'Game.Beat'", taken.Message);
        Assert.False(TimelineRegistry.TryResolveMarkerType("Game.Beat", out _));
    }

    // ---------------------------------------------------------------------
    // Context binders
    // ---------------------------------------------------------------------

    [Fact]
    public void ControlTrackBinder_DriveTimeControl_DrivesBoundTimeControl()
    {
        var bindingId = new TimelineBindingId("Clock");
        var clock = new RecordingTimeControl();
        var bindings = RootBindings().BindTimeControl(bindingId, clock);
        var track = Track("Control", BuiltinTrackTypeId.Control.AsHandle());
        var clip = new TimelineControlClip(
            new TimelineClipId("Drive"),
            0f,
            2f,
            bindingId,
            TimelineControlMode.DriveTimeControl
        );
        var context = Context(
            track,
            bindings,
            new[]
            {
                RootBindingSlot,
                new TimelineBindingSlot(bindingId, TimelineBindingKind.TimeControl, Required: true),
            }
        );
        var binder = new ControlTrackBinder();

        binder.OnClipEnter(context, clip);
        binder.Evaluate(context, clip, localTime: 0.75f, normalizedTime: 0.375f);
        binder.OnClipExit(context, clip);

        Assert.Equal(new[] { "Play", "SetTime", "Stop" }, clock.Calls);
        Assert.Equal(0.75f, Assert.Single(clock.Times));
    }

    [Fact]
    public void NestedTimelineTrackBinder_DrivesBoundTimeControl()
    {
        var bindingId = new TimelineBindingId("Nested");
        var nested = new RecordingTimeControl();
        var bindings = RootBindings().BindTimeControl(bindingId, nested);
        var track = Track("Nested", BuiltinTrackTypeId.NestedTimeline.AsHandle());
        var clip = new TimelineNestedTimelineClip(new TimelineClipId("Intro"), 0f, 2f, bindingId);
        var context = Context(
            track,
            bindings,
            new[]
            {
                RootBindingSlot,
                new TimelineBindingSlot(bindingId, TimelineBindingKind.TimeControl, Required: true),
            }
        );
        var binder = new NestedTimelineTrackBinder();

        binder.OnClipEnter(context, clip);
        binder.Evaluate(context, clip, localTime: 1.25f, normalizedTime: 0.625f);
        binder.OnClipExit(context, clip);

        Assert.Equal(new[] { "Play", "SetTime", "Stop" }, nested.Calls);
        Assert.Equal(1.25f, Assert.Single(nested.Times));
    }

    [Fact]
    public void PlayableTrackBinder_TimeControlBinding_DrivesBoundTimeControl()
    {
        var bindingId = new TimelineBindingId("Playable");
        var playable = new RecordingTimeControl();
        var bindings = RootBindings().BindTimeControl(bindingId, playable);
        var track = Track("Playable", BuiltinTrackTypeId.Playable.AsHandle());
        var clip = new TimelinePlayableClip(new TimelineClipId("Cue"), 0f, 1f, bindingId);
        var context = Context(
            track,
            bindings,
            new[]
            {
                RootBindingSlot,
                new TimelineBindingSlot(bindingId, TimelineBindingKind.TimeControl, Required: true),
            }
        );
        var binder = new PlayableTrackBinder();

        binder.OnClipEnter(context, clip);
        binder.Evaluate(context, clip, localTime: 0.5f, normalizedTime: 0.5f);
        binder.OnClipExit(context, clip);

        Assert.Equal(new[] { "Play", "SetTime", "Stop" }, playable.Calls);
        Assert.Equal(0.5f, Assert.Single(playable.Times));
    }

    private static TimelineEvaluationContext Context(
        TimelineTrack track,
        TimelineBindingSet bindings,
        IEnumerable<TimelineBindingSlot> bindingSlots
    )
    {
        var asset = Asset(2f, new[] { track }, bindings: bindingSlots);
        return new TimelineEvaluationContext(TimelineTestPlayers.Create(), asset, bindings, track, 0f);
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

        var track = Track("Move", id);
        track.AddClip(
            CurveClip(
                "move",
                0f,
                2f,
                new Curve<float>(new[] { new CurveKey<float>(0f, 0f) }, CurveInterpolation.Linear)
            )
        );

        var asset = Asset(2f, new[] { track });

        var player = TimelineTestPlayers.Create();
        Assert.Empty(player.Binders);

        player.SetTimeline(asset, RootBindings());
        Assert.IsType<RecordingBinder>(Assert.Single(player.Binders));
    }

    [Fact]
    public void Player_UnregisteredTypeId_LeavesBinderNull()
    {
        TimelineRegistry.Reset();
        var track = Track("X", new TrackTypeId(7));
        var asset = Asset(1f, new[] { track });
        var player = Player(asset);
        Assert.Null(Assert.Single(player.Binders));
    }

    [Fact]
    public void Player_UnregisteredTypeId_ThrowsOnDispatch()
    {
        TimelineRegistry.Reset();
        var track = Track("X", new TrackTypeId(7));
        track.AddClip(
            CurveClip("x", 0f, 1f, new Curve<float>(new[] { new CurveKey<float>(0f, 0f) }, CurveInterpolation.Linear))
        );

        var player = Player(Asset(1f, new[] { track }));
        player.Play();

        // The clip enter and the evaluation each fail, and the tick reports both.
        var ex = Assert.Throws<AggregateException>(() => player.Tick(0.5f));
        Assert.Equal(2, ex.InnerExceptions.Count);
        Assert.All(ex.InnerExceptions, inner => Assert.Contains("has no binder", inner.Message));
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

        var track = Track("Activation", id);
        var clip = ActivationClip("active", 1f, 2f);
        track.AddClip(clip);

        var player = Player(Asset(5f, new[] { track }));
        var binder = (RecordingBinder)player.Binders[0]!;

        player.Play();
        player.Tick(1.5f); // crosses StartTime=1
        Assert.Equal(("Enter", clip, 0f, 0f), binder.Calls[0]);

        player.Tick(0.5f); // still inside, no new enter
        Assert.Single(binder.Calls, c => c.Kind == "Enter");
    }

    [Fact]
    public void Player_ClipStartingAtZero_FiresOnClipEnterOnFirstTick()
    {
        TimelineRegistry.Reset();
        var id = new TrackTypeId(111);
        TimelineRegistry.Register<RecordingBinder>(id);

        var track = Track("Activation", id);
        var clip = ActivationClip("active", 0f, 2f);
        track.AddClip(clip);

        var player = Player(Asset(5f, new[] { track }));
        var binder = (RecordingBinder)player.Binders[0]!;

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

        var track = Track("Activation", id);
        var clip = ActivationClip("active", 0.5f, 1f);
        track.AddClip(clip);

        var player = Player(Asset(2f, new[] { track }), LoopMode.Loop);
        var binder = (RecordingBinder)player.Binders[0]!;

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

        var track = Track("Activation", id);
        var clip = ActivationClip("active", 1f, 2f); // [1, 3)
        track.AddClip(clip);

        var player = Player(Asset(5f, new[] { track }));
        var binder = (RecordingBinder)player.Binders[0]!;

        player.Play();
        player.Tick(4f); // crosses both StartTime=1 and EndTime=3
        Assert.Contains(binder.Calls, c => c.Kind == "Enter");
        Assert.Contains(binder.Calls, c => c.Kind == "Exit");
    }

    [Fact]
    public void Player_InsideClip_CallsEvaluateWithLocalTime()
    {
        TimelineRegistry.Reset();
        var id = new TrackTypeId(13);
        TimelineRegistry.Register<RecordingBinder>(id);

        var track = Track("Value", id);
        var clip = CurveClip(
            "value",
            0f,
            4f,
            new Curve<float>(new[] { new CurveKey<float>(0f, 0f) }, CurveInterpolation.Linear)
        );
        track.AddClip(clip);

        var player = Player(Asset(4f, new[] { track }));
        var binder = (RecordingBinder)player.Binders[0]!;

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

        var track = Track("Value", id);
        track.AddClip(ActivationClip("active", 0f, 2f));

        var player = Player(Asset(4f, new[] { track }));
        var binder = (RecordingBinder)player.Binders[0]!;
        track.Muted = true;

        player.Play();
        player.Tick(3f);
        Assert.Empty(binder.Calls);
    }

    [Fact]
    public void Player_UnresolvedBinding_Throws()
    {
        TimelineRegistry.Reset();
        var id = new TrackTypeId(15);
        TimelineRegistry.Register<RecordingBinder>(id);

        var track = Track("Activation", id, bindingId: new TimelineBindingId("Missing"));
        track.AddClip(ActivationClip("active", 0f, 2f));

        var player = TimelineTestPlayers.Create();
        player.SetTimeline(
            Asset(
                duration: 4f,
                tracks: new[] { track },
                bindings: new[]
                {
                    new TimelineBindingSlot(
                        new TimelineBindingId("Missing"),
                        TimelineBindingKind.Entity,
                        Required: true
                    ),
                }
            ),
            new TimelineBindingSet()
        );
        player.Play();
        // The clip enter and the evaluation each fail, and the tick reports both.
        var ex = Assert.Throws<AggregateException>(() => player.Tick(1f));
        Assert.Equal(2, ex.InnerExceptions.Count);
        Assert.All(ex.InnerExceptions, inner => Assert.Contains("could not be resolved", inner.Message));
    }

    // ---------------------------------------------------------------------
    // Sampler integrates with typed curve clips
    // ---------------------------------------------------------------------

    [Fact]
    public void Sampler_SamplingThroughCurveClip_ProducesExpectedValue()
    {
        // End-to-end: typed clip + sampler + Curve produce the linearly interpolated value.
        var curve = new Curve<Vector3>(
            new[] { new CurveKey<Vector3>(0f, Vector3.Zero), new CurveKey<Vector3>(2f, new Vector3(2f, 4f, 6f)) },
            CurveInterpolation.Linear
        );
        var clip = CurveClip("curve", startTime: 1f, duration: 2f, curve);

        float local = TimelineSampler.ClipLocalTime(clip, 2f);
        Assert.Equal(1f, local);

        var sampled = clip.Curve.Sample(local);
        Assert.Equal(1f, sampled.X, 1e-5f);
        Assert.Equal(2f, sampled.Y, 1e-5f);
        Assert.Equal(3f, sampled.Z, 1e-5f);
    }
}
