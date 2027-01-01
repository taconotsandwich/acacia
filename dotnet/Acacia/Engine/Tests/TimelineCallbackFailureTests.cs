using Acacia.Engine.Animation;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Timeline;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// A binder callback that throws does not stop the player's other callbacks. The player
/// finishes the operation and commits its state, then rethrows: one failure as itself, several
/// as an <see cref="AggregateException"/>.
/// </summary>
public sealed class TimelineCallbackFailureTests : IDisposable
{
    private static readonly TrackTypeId Failing = new(72101);

    private readonly List<string> _log = new();
    private readonly HashSet<string> _failOn = new(StringComparer.Ordinal);
    private int _tracks;

    public TimelineCallbackFailureTests()
    {
        TimelineRegistry.Reset();
        TimelineRegistry.Register(Failing, () => new FailingBinder(_log, _failOn));
    }

    public void Dispose() => TimelineRegistry.ResetForPlayExit();

    [Fact]
    public void EnterThatThrows_DoesNotStopTheEntersOnOtherTracks()
    {
        _failOn.Add("enter A");
        var player = Player(NewTrack(Clip("A", 1f, 1f)), NewTrack(Clip("B", 1f, 1f)));

        var error = Assert.Throws<InvalidOperationException>(() => player.Tick(1.5f));

        Assert.Equal("enter A failed", error.Message);
        Assert.Equal(new[] { "enter A", "enter B" }, Transitions);
        // An enter that throws still counts as entered, so its exit can undo partial work.
        Assert.Equal(new[] { "A", "B" }, EnteredIds(player));
    }

    [Fact]
    public void TickThatThrows_StillMovesTheHead_AndTheNextTickNeitherRepeatsNorThrows()
    {
        _failOn.Add("enter A");
        var player = Player(NewTrack(Clip("A", 1f, 1f)));

        Assert.Throws<InvalidOperationException>(() => player.Tick(1.5f));
        Assert.Equal(1.5f, player.CurrentTime);

        player.Tick(0.25f);
        Assert.Equal(new[] { "enter A" }, Transitions);

        player.Tick(0.5f);
        Assert.Equal(new[] { "enter A", "exit A" }, Transitions);
        Assert.Empty(player.EnteredClips);
    }

    [Fact]
    public void EvaluateThatThrows_DoesNotFreezeTheHead()
    {
        _failOn.Add("evaluate A");
        var player = Player(NewTrack(Clip("A", 0f, 3f)));

        Assert.Throws<InvalidOperationException>(() => player.Tick(1f));
        Assert.Throws<InvalidOperationException>(() => player.Tick(1f));

        Assert.Equal(2f, player.CurrentTime);
        Assert.Equal(new[] { "enter A", "evaluate A", "evaluate A" }, _log);
    }

    [Fact]
    public void SeveralFailuresInOneTick_SurfaceAsOneAggregateException()
    {
        _failOn.UnionWith(new[] { "exit A", "enter B", "evaluate B" });
        var player = Player(NewTrack(Clip("A", 0f, 1f)), NewTrack(Clip("B", 1f, 1f)));
        player.Tick(0.5f);

        var error = Assert.Throws<AggregateException>(() => player.Tick(1f));

        Assert.Equal(
            new[] { "exit A failed", "enter B failed", "evaluate B failed" },
            error.InnerExceptions.Select(inner => inner.Message)
        );
        Assert.Equal(1.5f, player.CurrentTime);
        Assert.Equal(new[] { "B" }, EnteredIds(player));
    }

    [Fact]
    public void StopWithAnExitThatThrows_StillStopsAndExitsEveryClip()
    {
        _failOn.Add("exit A");
        var player = Player(NewTrack(Clip("A", 0f, 2f)), NewTrack(Clip("B", 0f, 2f)));
        player.Tick(0.5f);

        Assert.Throws<InvalidOperationException>(() => player.Stop());

        Assert.Equal(TimelinePlaybackState.Stopped, player.State);
        Assert.Equal(new[] { "enter A", "enter B", "exit A", "exit B" }, Transitions);
        Assert.Empty(player.EnteredClips);
    }

    [Fact]
    public void InvalidWrapMode_StopsAndExitsEveryClipWhileReportingBothFailures()
    {
        var player = Player(NewTrack(Clip("A", 0f, 2f)), NewTrack(Clip("B", 0f, 2f)));
        player.Tick(0.5f);
        _failOn.Add("exit A");
        player.LoopMode = (LoopMode)byte.MaxValue;

        var error = Assert.Throws<AggregateException>(() => player.Tick(0.25f));

        Assert.IsType<ArgumentOutOfRangeException>(error.InnerExceptions[0]);
        Assert.Equal("exit A failed", error.InnerExceptions[1].Message);
        Assert.Equal(TimelinePlaybackState.Stopped, player.State);
        Assert.Empty(player.EnteredClips);
        Assert.Equal(new[] { "enter A", "enter B", "exit A", "exit B" }, Transitions);
        player.Tick(0.25f);
    }

    [Fact]
    public void SetTimelineWithAnExitThatThrows_StillAssignsTheNewTimeline()
    {
        _failOn.Add("exit A");
        var player = Player(NewTrack(Clip("A", 0f, 2f)));
        player.Tick(0.5f);
        var next = Asset(4f, new[] { NewTrack(Clip("B", 0f, 2f)) });

        Assert.Throws<InvalidOperationException>(() => player.SetTimeline(next, RootBindings()));

        Assert.Same(next, player.Timeline);
        player.Tick(0.25f);
        Assert.Equal(new[] { "enter A", "exit A", "enter B" }, Transitions);
    }

    private IEnumerable<string> Transitions =>
        _log.Where(entry => !entry.StartsWith("evaluate ", StringComparison.Ordinal));

    private static IEnumerable<string> EnteredIds(TimelinePlayer player) =>
        player.EnteredClips.Select(clip => clip.Id.Value);

    private TimelineTrack NewTrack(params TimelineClip[] clips)
    {
        var track = Track($"T{++_tracks}", Failing);
        foreach (var clip in clips)
            track.AddClip(clip);
        return track;
    }

    private static TimelinePlayer Player(params TimelineTrack[] tracks)
    {
        var player = TimelineTestPlayers.Create();
        player.SetTimeline(Asset(4f, tracks), RootBindings());
        player.Play();
        return player;
    }

    /// <summary>Logs every call and throws for the calls listed in <c>failOn</c>.</summary>
    private sealed class FailingBinder(List<string> log, HashSet<string> failOn) : ITrackBinder
    {
        public void Evaluate(Entity entity, TimelineClip clip, float localTime, float normalizedTime) =>
            Record($"evaluate {clip.Id}");

        public void OnClipEnter(Entity entity, TimelineClip clip) => Record($"enter {clip.Id}");

        public void OnClipExit(Entity entity, TimelineClip clip) => Record($"exit {clip.Id}");

        private void Record(string call)
        {
            log.Add(call);
            if (failOn.Contains(call))
                throw new InvalidOperationException($"{call} failed");
        }
    }
}
