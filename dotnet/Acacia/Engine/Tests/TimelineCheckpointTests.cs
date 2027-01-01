using Acacia.Engine.Animation;
using Acacia.Engine.Curves;
using Acacia.Engine.Timeline;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class TimelineCheckpointTests : IDisposable
{
    private static readonly Entity Target = new Entity(0x100000011);
    private static readonly TrackTypeId ValueType = new(93401);
    private readonly Dictionary<Entity, float> _values = new() { [Target] = 3 };

    public TimelineCheckpointTests()
    {
        TimelineBlendCoordinator.ResetForTests();
        TimelineRegistry.Reset();
        TimelineRegistry.Register<NestedTimelineTrackBinder>(BuiltinTrackTypeId.NestedTimeline.AsHandle());
        TimelineRegistry.Register(ValueType, () => new TimelineStoreBinder<float>("test.value", _values));
    }

    public void Dispose()
    {
        TimelineBlendCoordinator.ResetForTests();
        TimelineRegistry.ResetForPlayExit();
    }

    private TimelinePlayer Player(LoopMode mode = LoopMode.Once, float value = 10)
    {
        var track = Track("value", ValueType);
        track.AddClip(
            CurveClip(
                "curve",
                0,
                2,
                new Curve<float>(
                    new[] { new CurveKey<float>(0, value), new CurveKey<float>(2, value + 4) },
                    CurveInterpolation.Linear
                )
            )
        );
        var player = TimelineTestPlayers.Create(mode);
        player.SetTimeline(Asset(2, new[] { track }), RootBindings(Target));
        player.Play();
        return player;
    }

    private static void Frame(float dt, params TimelinePlayer[] players)
    {
        foreach (var player in players)
            player.Tick(dt);
        TimelineBlendCoordinator.Flush();
    }

    [Theory]
    [InlineData(LoopMode.Once, 1f)]
    [InlineData(LoopMode.Loop, 1f)]
    [InlineData(LoopMode.PingPong, 1f)]
    [InlineData(LoopMode.Loop, 2f)]
    public void RestoreReplayPreservesClockSettingsDirectionAndPropertyBaseline(LoopMode wrap, float speed)
    {
        var player = Player(wrap);
        player.Speed = speed;
        player.Seek(0.7f);
        Frame(0.2f, player);
        var checkpoint = TimelineCheckpoint.Capture(player);
        Frame(2.4f, player);
        float time = player.CurrentTime,
            value = _values[Target];
        var state = player.State;
        player.Speed = 7;
        player.Weight = 0.2f;
        checkpoint.Restore();
        Assert.Equal(speed, player.Speed);
        Assert.Equal(1, player.Weight);
        Frame(2.4f, player);
        Assert.Equal(time, player.CurrentTime);
        Assert.Equal(value, _values[Target]);
        Assert.Equal(state, player.State);
        player.Stop();
        Assert.Equal(3, _values[Target]);
    }

    [Fact]
    public void PausedAndOverlappingPlayersRestoreAsOneOwnershipGroup()
    {
        var a = Player(value: 10);
        var b = Player(value: 30);
        Frame(0.4f, a, b);
        a.Pause();
        b.Pause();
        Assert.Throws<InvalidOperationException>(() => TimelineCheckpoint.Capture(a));
        var checkpoint = TimelineCheckpoint.Capture(a, b);
        float value = _values[Target];
        a.Stop();
        b.Stop();
        Assert.Equal(3, _values[Target]);
        checkpoint.Restore();
        Assert.Equal(value, _values[Target]);
        Assert.Equal(TimelinePlaybackState.Paused, a.State);
        Assert.Single(a.EnteredClips);
        a.Stop();
        Assert.Equal(value, _values[Target]);
        b.Stop();
        Assert.Equal(3, _values[Target]);
    }

    [Fact]
    public void NewExternalOwnerOrChangedRevisionRejectsWithoutMovingPlayback()
    {
        var a = Player();
        Frame(0.2f, a);
        var checkpoint = TimelineCheckpoint.Capture(a);
        var b = Player(value: 50);
        Frame(0.3f, a, b);
        float before = a.CurrentTime,
            value = _values[Target];
        Assert.Throws<InvalidOperationException>(() => checkpoint.Restore());
        Assert.Equal(before, a.CurrentTime);
        Assert.Equal(value, _values[Target]);
        b.Stop();
        a.Timeline!.Tracks[0].Clips[0].SpeedMultiplier = 2;
        Assert.Throws<InvalidOperationException>(() => checkpoint.Restore());
        Assert.Equal(before, a.CurrentTime);
        a.Timeline.Tracks[0].Clips[0].SpeedMultiplier = 1;
        a.Bindings!.BindEntity(RootBindingId, Target);
        Assert.Throws<InvalidOperationException>(() => checkpoint.Restore());
        Assert.Equal(before, a.CurrentTime);
    }

    [Fact]
    public void MissingPropertyPendingPostsAndDestroyedPlayersReject()
    {
        var player = Player();
        player.Tick(0.2f);
        Assert.Throws<InvalidOperationException>(() => TimelineCheckpoint.Capture(player));
        TimelineBlendCoordinator.Flush();
        var checkpoint = TimelineCheckpoint.Capture(player);
        _values.Remove(Target);
        Assert.Throws<InvalidOperationException>(() => checkpoint.Restore());
        _values[Target] = 7;
        ((IOnDestroy)player).OnDestroy();
        Assert.Throws<InvalidOperationException>(() => checkpoint.Restore());
    }

    [Fact]
    public void NestedPlayersAreCapturedWithoutReplayingEnterOrExit()
    {
        var child = Player();
        var id = new TimelineBindingId("child");
        var track = Track("nested", BuiltinTrackTypeId.NestedTimeline.AsHandle(), bindingId: id);
        track.AddClip(new TimelineNestedTimelineClip(new("nested"), 0, 2, id));
        var parent = TimelineTestPlayers.Create();
        parent.SetTimeline(
            Asset(
                3,
                new[] { track },
                bindings: new[] { new TimelineBindingSlot(id, TimelineBindingKind.TimeControl, true) }
            ),
            new TimelineBindingSet().BindTimeControl(id, child)
        );
        parent.Play();
        Frame(0.3f, parent, child);
        var checkpoint = TimelineCheckpoint.Capture(parent);
        float childTime = child.CurrentTime;
        Frame(0.4f, parent, child);
        parent.Stop();
        checkpoint.Restore();
        Assert.Equal(childTime, child.CurrentTime);
        Assert.Equal(TimelinePlaybackState.Playing, child.State);
        Assert.Single(parent.EnteredClips);
        Assert.Single(child.EnteredClips);
    }

    [Fact]
    public void RepeatedRestoreAndPlaySessionInvalidation()
    {
        var player = Player();
        Frame(0.2f, player);
        var checkpoint = TimelineCheckpoint.Capture(player);
        float saved = _values[Target];
        for (int i = 0; i < 3; i++)
        {
            Frame(0.3f, player);
            checkpoint.Restore();
            Assert.Equal(0.2f, player.CurrentTime);
            Assert.Equal(saved, _values[Target]);
        }
        TimelineBlendCoordinator.ResetForPlayExit();
        Assert.Throws<InvalidOperationException>(() => checkpoint.Restore());
    }

    [Fact]
    public void AssignmentReplacementRejectsBeforeChangingAnotherPlayer()
    {
        var a = Player();
        var b = Player();
        Frame(0.2f, a, b);
        var checkpoint = TimelineCheckpoint.Capture(a, b);
        Frame(0.3f, a, b);
        b.SetTimeline(Asset(2, Array.Empty<TimelineTrack>()), RootBindings(Target));
        Assert.Throws<InvalidOperationException>(() => checkpoint.Restore());
        Assert.Equal(0.5f, a.CurrentTime);
    }

    [Fact]
    public void NestedCycleRejectsWithoutPlayingEitherPlayer()
    {
        var a = TimelineTestPlayers.Create();
        var b = TimelineTestPlayers.Create();
        var id = new TimelineBindingId("nested");
        var track = Track("nested", BuiltinTrackTypeId.NestedTimeline.AsHandle(), bindingId: id);
        track.AddClip(new TimelineNestedTimelineClip(new("nested"), 0, 2, id));
        var asset = Asset(
            2,
            new[] { track },
            bindings: new[] { new TimelineBindingSlot(id, TimelineBindingKind.TimeControl, true) }
        );
        a.SetTimeline(asset, new TimelineBindingSet().BindTimeControl(id, b));
        b.SetTimeline(asset, new TimelineBindingSet().BindTimeControl(id, a));
        Assert.Throws<InvalidOperationException>(() => TimelineCheckpoint.Capture(a));
        Assert.Equal(TimelinePlaybackState.Stopped, a.State);
        Assert.Equal(TimelinePlaybackState.Stopped, b.State);
    }
}
