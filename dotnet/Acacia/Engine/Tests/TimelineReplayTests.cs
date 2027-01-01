using Acacia.Engine.Animation;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Curves;
using Acacia.Engine.Timeline;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class TimelineReplayTests : IDisposable
{
    private static readonly Entity Target = new Entity(0x100000321);
    private static readonly TrackTypeId Calls = new(93712);
    private int _calls;
    private bool _enabled;
    private float _parameter = 3;

    public TimelineReplayTests()
    {
        TimelineBlendCoordinator.ResetForTests();
        TimelineRegistry.Reset();
        TimelineRegistry.Register(Calls, () => new CallBinder(() => _calls++));
        TimelineRegistry.Register(BuiltinTrackTypeId.Activation.AsHandle(), () =>
            new ActivationBinder(_ => _enabled, (_, value) => _enabled = value)
        );
        TimelineRegistry.Register(BuiltinTrackTypeId.Control.AsHandle(), () =>
            new ControlTrackBinder(
                _ => _enabled,
                (_, value) => _enabled = value,
                _ => throw new Exception("Must not spawn"),
                _ => throw new Exception("Must not destroy")
            )
        );
        TimelineRegistry.Register(BuiltinTrackTypeId.AnimationOverride.AsHandle(), () =>
            new AnimationOverrideBinder((_, _) => _parameter, (_, _, value) => _parameter = value)
        );
        TimelineRegistry.Register<NestedTimelineTrackBinder>(BuiltinTrackTypeId.NestedTimeline.AsHandle());
    }

    public void Dispose()
    {
        TimelineBlendCoordinator.ResetForTests();
        TimelineRegistry.ResetForPlayExit();
    }

    private static TimelinePlayer Player(TimelineDefinition definition, LoopMode wrap = LoopMode.Once)
    {
        var player = TimelineTestPlayers.Create(wrap);
        player.SetTimeline(definition, RootBindings(Target));
        player.Play();
        return player;
    }

    [Theory]
    [InlineData(false, 1)]
    [InlineData(true, 2)]
    public void ExplicitPolicyControlsCallsMarkersAndCompletion(bool dispatchEvents, int expected)
    {
        var policy = dispatchEvents ? TimelineReplayPolicy.DispatchEvents : TimelineReplayPolicy.SuppressEvents;
        var track = Track("calls", Calls);
        track.AddClip(Clip("call", 0.5f, 0));
        var player = Player(Asset(1, new[] { track }, new[] { Marker("mark", 0.5f) }));
        int markers = 0,
            finished = 0;
        player.Marker += _ => markers++;
        player.OnFinished += () => finished++;
        var checkpoint = TimelineCheckpoint.Capture(player);
        player.Tick(1);
        Assert.Throws<InvalidOperationException>(() => checkpoint.Restore());
        Assert.Equal(1, player.CurrentTime);
        using (checkpoint.BeginReplay(policy))
        {
            Assert.True(player.IsReplaying);
            Assert.Throws<InvalidOperationException>(() => checkpoint.BeginReplay(policy));
            Assert.Throws<InvalidOperationException>(() => TimelineCheckpoint.Capture(player));
            Assert.Throws<InvalidOperationException>(() => player.SetTimeline(Asset(2), RootBindings(Target)));
            player.Tick(1);
        }
        Assert.False(player.IsReplaying);
        Assert.Equal(expected, _calls);
        Assert.Equal(expected, markers);
        Assert.Equal(expected, finished);
        player.Play();
        player.Tick(1);
        Assert.Equal(expected + 1, _calls);
        Assert.Equal(expected + 1, markers);
    }

    [Fact]
    public void SuppressedCrossingsStayConsumedAfterScopeEnds()
    {
        var track = Track("calls", Calls);
        track.AddClip(Clip("call", 0.5f, 0));
        var player = Player(Asset(2, new[] { track }, new[] { Marker("mark", 0.5f) }), LoopMode.Loop);
        int markers = 0;
        player.Marker += _ => markers++;
        var checkpoint = TimelineCheckpoint.Capture(player);
        using (checkpoint.BeginReplay(TimelineReplayPolicy.SuppressEvents))
            player.Tick(0.5f);
        player.Tick(0.1f);
        Assert.Equal(0, _calls);
        Assert.Equal(0, markers);
        player.Tick(2);
        Assert.Equal(1, _calls);
        Assert.Equal(1, markers);
    }

    [Fact]
    public void NestedReplaySuppressesChildNotificationsToo()
    {
        var child = Player(Asset(2, markers: new[] { Marker("mark", 0.5f) }));
        int markers = 0;
        child.Marker += _ => markers++;
        var id = new TimelineBindingId("child");
        var track = Track("nested", BuiltinTrackTypeId.NestedTimeline.AsHandle());
        track.AddClip(new TimelineNestedTimelineClip(new("child"), 0, 2, id));
        var parent = TimelineTestPlayers.Create();
        parent.SetTimeline(Asset(2, new[] { track }), RootBindings(Target).BindTimeControl(id, child));
        parent.Play();
        parent.Tick(0.1f);
        child.Tick(0);
        var checkpoint = TimelineCheckpoint.Capture(parent);
        using (checkpoint.BeginReplay(TimelineReplayPolicy.SuppressEvents))
        {
            Assert.True(child.IsReplaying);
            child.Tick(0.5f);
        }
        Assert.Equal(0, markers);
        Assert.False(child.IsReplaying);
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void ActivationAndControlRestoreEnteredStateAndOriginalBaseline(bool control)
    {
        var track = Track("enabled", (control ? BuiltinTrackTypeId.Control : BuiltinTrackTypeId.Activation).AsHandle());
        track.AddClip(
            control
                ? new TimelineControlClip(new("enable"), 0, 1, RootBindingId, TimelineControlMode.EnableEntity)
                : ActivationClip("enable", 0, 1)
        );
        var player = Player(Asset(2, new[] { track }));
        player.Tick(0.2f);
        Assert.True(_enabled);
        var checkpoint = TimelineCheckpoint.Capture(player);
        player.Tick(1);
        Assert.False(_enabled);
        checkpoint.Restore();
        Assert.True(_enabled);
        player.Tick(1);
        Assert.False(_enabled);
        checkpoint.Restore();
        player.Stop();
        Assert.False(_enabled);
    }

    [Fact]
    public void AnimationOverrideRestoresItsPreOverrideBaseline()
    {
        var track = Track("animation", BuiltinTrackTypeId.AnimationOverride.AsHandle());
        track.AddClip(
            AnimationOverrideClip(
                "speed",
                0,
                1,
                new Curve<float>(new[] { new CurveKey<float>(0, 9) }, CurveInterpolation.Linear),
                "Speed"
            )
        );
        var player = Player(Asset(2, new[] { track }));
        player.Tick(0.2f);
        var checkpoint = TimelineCheckpoint.Capture(player);
        player.Stop();
        Assert.Equal(3, _parameter);
        checkpoint.Restore();
        Assert.Equal(9, _parameter);
        player.Stop();
        Assert.Equal(3, _parameter);
    }

    [Fact]
    public void PrefabSpawningIsRejectedBeforeAnyPlayback()
    {
        var track = Track("spawn", BuiltinTrackTypeId.Control.AsHandle());
        track.AddClip(new TimelineControlClip(new("spawn"), 1, 1, RootBindingId, TimelineControlMode.SpawnPrefab));
        var player = Player(Asset(3, new[] { track }));
        Assert.Throws<NotSupportedException>(() => TimelineCheckpoint.Capture(player));
        Assert.Equal(0, player.CurrentTime);
        Assert.Empty(player.EnteredClips);
    }

    private sealed class CallBinder(Action call) : ITrackBinder, ITimelineCheckpointBinder
    {
        public void Evaluate(Entity entity, TimelineClip clip, float localTime, float normalizedTime) { }

        public void OnClipEnter(Entity entity, TimelineClip clip) => call();

        public ITimelineTrackCheckpoint CaptureCheckpoint(TimelineEvaluationContext context) =>
            TimelineTrackCheckpoint.Stateless;
    }
}
