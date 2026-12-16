using Acacia.Engine.CompilerServices;
using Acacia.Engine.Timeline;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Every clip a player enters gets exactly one exit: when the head plays out of it or jumps away
/// from it, and when the player stops, finishes, is disabled or destroyed, or replaces its
/// timeline.
/// </summary>
/// <remarks>
/// Recording binders, one plain and one that reads the evaluation context, log each enter, exit
/// and evaluation in one shared list, so the tests see the order across tracks.
/// </remarks>
public sealed class TimelineClipLifecycleTests : IDisposable
{
    private static readonly TrackTypeId Plain = new(72001);
    private static readonly TrackTypeId Context = new(72002);
    private static readonly TrackTypeId AssetOwning = new(72003);

    private readonly List<string> _log = new();
    private int _binders;
    private int _tracks;

    public TimelineClipLifecycleTests()
    {
        TimelineRegistry.Reset();
        TimelineRegistry.Register(Plain, () => new RecordingBinder(_log));
        TimelineRegistry.Register(Context, () => new RecordingContextBinder(_log));
        TimelineRegistry.Register(AssetOwning, () => new AssetOwningBinder(_log, ++_binders));
    }

    public void Dispose() => TimelineRegistry.ResetForPlayExit();

    // -----------------------------------------------------------------
    // Forward travel
    // -----------------------------------------------------------------

    [Fact]
    public void OnceRun_ExitsEveryClipItEnters()
    {
        var player = Player(
            4f,
            WrapMode.Once,
            NewTrack(Context, Clip("A", 0f, 1f), Clip("B", 1.5f, 1f)),
            NewTrack(Plain, Clip("C", 3f, 2f))
        );
        player.Play();

        while (player.State == PlaybackState.Playing)
            player.Tick(0.5f);

        Assert.Equal(new[] { "enter A", "exit A", "enter B", "exit B", "enter C", "exit C" }, Transitions);
        Assert.Empty(player.EnteredClips);
    }

    [Fact]
    public void ClipInsideOneTick_EntersThenExits()
    {
        var player = Player(4f, WrapMode.Once, NewTrack(Plain, Clip("A", 1f, 0.5f)));
        player.Play();

        player.Tick(3f);

        Assert.Equal(new[] { "enter A", "exit A" }, Transitions);
        Assert.Empty(player.EnteredClips);
    }

    [Fact]
    public void AdjacentClipsOnDifferentTracks_ExitBeforeTheNextEnters()
    {
        // The later clip is on the earlier track, so track order alone would enter it first.
        var player = Player(
            4f,
            WrapMode.Once,
            NewTrack(Plain, Clip("B", 1f, 1f)),
            NewTrack(Context, Clip("A", 0f, 1f))
        );
        player.Play();

        player.Tick(0.5f);
        player.Tick(1f);

        Assert.Equal(new[] { "enter A", "exit A", "enter B" }, Transitions);
        Assert.Equal(new[] { "B" }, EnteredIds(player));
    }

    [Fact]
    public void PlayFromAnInitialTimeInsideAClip_EntersItOnTheFirstTick()
    {
        var player = Player(4f, WrapMode.Once, NewTrack(Plain, Clip("A", 1f, 2f)));
        player.InitialTime = 2f;
        player.Play();

        player.Tick(0.25f);

        Assert.Equal(new[] { "enter A" }, Transitions);
        Assert.Equal(new[] { "A" }, EnteredIds(player));
    }

    [Fact]
    public void ClipEndingPastTheTimeline_ExitsWhenOncePlaybackFinishes()
    {
        var player = Player(4f, WrapMode.Once, NewTrack(Plain, Clip("A", 3f, 3f)));
        player.OnFinished += () => _log.Add("finished");
        player.Play();

        player.Tick(3.5f);
        player.Tick(1f);

        Assert.Equal(new[] { "enter A", "exit A", "finished" }, Transitions);
        Assert.Equal(PlaybackState.Stopped, player.State);
        Assert.Empty(player.EnteredClips);
    }

    [Fact]
    public void MutingATrack_StillExitsTheClipItEntered()
    {
        var track = NewTrack(Plain, Clip("A", 0f, 1f), Clip("B", 2f, 1f));
        var player = Player(4f, WrapMode.Once, track);
        player.Play();
        player.Tick(0.5f);

        track.Muted = true;
        player.Tick(2f);

        Assert.Equal(new[] { "enter A", "exit A" }, Transitions);
        Assert.Empty(player.EnteredClips);
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void MutingAndUnmutingMidClip_ReconcilesWithoutMovingTheHead(bool contextual)
    {
        var track = NewTrack(contextual ? Context : Plain, Clip("A", 0f, 2f));
        var player = Player(4f, WrapMode.Once, track);
        player.Play();
        player.Tick(0.5f);

        track.Muted = true;
        player.Tick(0f);
        Assert.Equal(new[] { "enter A", "exit A" }, Transitions);
        Assert.Empty(player.EnteredClips);

        track.Muted = false;
        player.Tick(0f);
        player.Tick(0.25f);
        Assert.Equal(new[] { "enter A", "exit A", "enter A" }, Transitions);
        Assert.Equal(new[] { "A" }, EnteredIds(player));
    }

    // -----------------------------------------------------------------
    // Backward travel and wraps
    // -----------------------------------------------------------------

    [Fact]
    public void LoopWithNegativeSpeed_FiresInTravelOrderAndBalances()
    {
        var player = Player(
            4f,
            WrapMode.Loop,
            NewTrack(Context, Clip("A", 0.5f, 1f)),
            NewTrack(Plain, Clip("B", 2f, 1f))
        );
        player.Speed = -1f;
        player.Play();

        for (int i = 0; i < 16; i++)
            player.Tick(0.25f);
        // A tick covering a whole cycle orders the events the same way.
        player.Tick(4f);

        string[] cycle = { "enter B", "exit B", "enter A", "exit A" };
        Assert.Equal(cycle.Concat(cycle), Transitions);
        Assert.Empty(player.EnteredClips);
    }

    [Fact]
    public void PingPongCycle_FiresInTravelOrderAndBalances()
    {
        var player = Player(
            4f,
            WrapMode.PingPong,
            NewTrack(Context, Clip("A", 0f, 1f)),
            NewTrack(Plain, Clip("C", 1.5f, 1f), Clip("B", 3f, 1f))
        );
        player.Play();

        for (int i = 0; i < 16; i++)
            player.Tick(0.5f);

        Assert.Equal(
            new[]
            {
                "enter A",
                "exit A",
                "enter C",
                "exit C",
                "enter B",
                "exit B",
                "enter B",
                "exit B",
                "enter C",
                "exit C",
                "enter A",
            },
            Transitions
        );
        Assert.Equal(new[] { "A" }, EnteredIds(player));
        player.Stop();
        Assert.Equal("exit A", Transitions.Last());
    }

    [Fact]
    public void LoopWrapForward_ExitsAndReentersAClipCoveringTheWrapPointOncePerCycle()
    {
        var player = Player(2f, WrapMode.Loop, NewTrack(Plain, Clip("A", 0f, 2f)));
        player.Play();

        // Every fourth tick lands exactly on the wrap point.
        for (int i = 0; i < 8; i++)
            player.Tick(0.5f);

        Assert.Equal(new[] { "enter A", "exit A", "enter A", "exit A", "enter A" }, Transitions);
        Assert.Equal(new[] { "A" }, EnteredIds(player));
    }

    [Fact]
    public void LoopWrapBackward_ExitsAndReentersAClipCoveringTheWrapPointOncePerCycle()
    {
        var player = Player(2f, WrapMode.Loop, NewTrack(Context, Clip("A", 0f, 2f)));
        player.Speed = -1f;
        player.InitialTime = 1f;
        player.Play();

        for (int i = 0; i < 8; i++)
            player.Tick(0.5f);

        Assert.Equal(new[] { "enter A", "exit A", "enter A", "exit A", "enter A" }, Transitions);
        Assert.Equal(new[] { "A" }, EnteredIds(player));
    }

    // -----------------------------------------------------------------
    // Jumps
    // -----------------------------------------------------------------

    [Theory]
    [InlineData(0.5f)]
    [InlineData(3f)]
    public void SeekOutOfAClip_ExitsItOnTheNextTick(float target)
    {
        var player = Player(4f, WrapMode.Once, NewTrack(Plain, Clip("A", 1f, 1f)));
        player.Play();
        player.Tick(1.5f);

        player.Seek(target);
        Assert.Equal(new[] { "enter A" }, Transitions);

        player.Tick(0.25f);
        Assert.Equal(new[] { "enter A", "exit A" }, Transitions);
        Assert.Empty(player.EnteredClips);
    }

    [Theory]
    [InlineData(0.5f)]
    [InlineData(3.5f)]
    public void SeekIntoAClip_EntersItOnTheNextTick(float from)
    {
        var player = Player(4f, WrapMode.Once, NewTrack(Context, Clip("A", 2f, 1f)));
        player.InitialTime = from;
        player.Play();
        player.Tick(0f);

        player.Seek(2.5f);
        player.Tick(0.25f);

        Assert.Equal(new[] { "enter A" }, Transitions);
        Assert.Equal(new[] { "A" }, EnteredIds(player));
    }

    [Fact]
    public void SeekAcrossAClip_FiresNothingForIt()
    {
        var player = Player(4f, WrapMode.Once, NewTrack(Plain, Clip("A", 1f, 1f)));
        player.Play();
        player.Tick(0.5f);

        player.Seek(3f);
        player.Tick(0.25f);
        player.Seek(0.5f);
        player.Tick(0.25f);

        Assert.Empty(Transitions);
        Assert.Empty(player.EnteredClips);
    }

    [Fact]
    public void TwoSeeksInOneFrame_FireOnlyTheNetChange()
    {
        var player = Player(
            6f,
            WrapMode.Once,
            NewTrack(Plain, Clip("A", 0f, 1f), Clip("B", 2f, 1f)),
            NewTrack(Context, Clip("C", 4f, 1f))
        );
        player.Play();
        player.Tick(0.5f);

        player.Seek(2.5f);
        player.Seek(4.5f);
        player.Tick(0f);

        Assert.Equal(new[] { "enter A", "exit A", "enter C" }, Transitions);
        Assert.Equal(new[] { "C" }, EnteredIds(player));
    }

    [Fact]
    public void SeekWhilePaused_FiresNothingUntilPlaybackResumes()
    {
        var player = Player(4f, WrapMode.Once, NewTrack(Plain, Clip("A", 1f, 1f), Clip("B", 3f, 0.5f)));
        player.Play();
        player.Tick(1.5f);
        player.Pause();

        player.Seek(3.25f);
        player.Tick(0.25f);
        Assert.Equal(new[] { "enter A" }, Transitions);

        player.Play();
        player.Tick(0f);
        Assert.Equal(new[] { "enter A", "exit A", "enter B" }, Transitions);
        Assert.Equal(new[] { "B" }, EnteredIds(player));
    }

    // -----------------------------------------------------------------
    // Stop and SetTimeline
    // -----------------------------------------------------------------

    [Fact]
    public void Stop_ExitsEveryEnteredClipAtOnce()
    {
        var player = Player(
            4f,
            WrapMode.Once,
            NewTrack(Context, Clip("A", 0f, 2f)),
            NewTrack(Plain, Clip("B", 1f, 2f))
        );
        player.Play();
        player.Tick(1.5f);

        player.Stop();

        Assert.Equal(new[] { "enter A", "enter B", "exit A", "exit B" }, Transitions);
        Assert.Empty(player.EnteredClips);
        Assert.Equal(1.5f, player.CurrentTime);
    }

    [Fact]
    public void StopThenPlay_EntersAgainWithoutADoubleEnter()
    {
        var player = Player(4f, WrapMode.Once, NewTrack(Plain, Clip("A", 0f, 2f)));
        player.Play();
        player.Tick(0.5f);

        player.Stop();
        player.Play();
        player.Tick(0.5f);

        Assert.Equal(new[] { "enter A", "exit A", "enter A" }, Transitions);
        Assert.Equal(new[] { "A" }, EnteredIds(player));
    }

    [Fact]
    public void SetTimeline_ExitsTheOldClipsThroughTheOldBindersBeforeReleasingTheirAssets()
    {
        var player = Player(4f, WrapMode.Once, NewTrack(AssetOwning, Clip("A", 0f, 2f)));
        player.Play();
        player.Tick(0.5f);

        player.SetTimeline(Asset(4f, new[] { NewTrack(AssetOwning, Clip("B", 0f, 2f)) }), RootBindings());

        Assert.Equal(
            new[] { "binder 1 load", "binder 1 enter A", "binder 2 load", "binder 1 exit A", "binder 1 release" },
            Transitions
        );
        Assert.Empty(player.EnteredClips);
    }

    [Fact]
    public void SetTimeline_EntersTheNewClipsAtTheHeadOnTheNextTick()
    {
        var player = Player(4f, WrapMode.Once, NewTrack(Plain, Clip("A", 3f, 1f)));
        player.Play();
        player.Tick(0.5f);

        player.SetTimeline(Asset(4f, new[] { NewTrack(Context, Clip("B", 0f, 2f)) }), RootBindings());
        Assert.Empty(Transitions);

        player.Tick(0.25f);
        Assert.Equal(new[] { "enter B" }, Transitions);
        Assert.Equal(new[] { "B" }, EnteredIds(player));
    }

    // -----------------------------------------------------------------
    // OnDisable and OnDestroy
    // -----------------------------------------------------------------

    [Fact]
    public void Disable_ExitsEveryClip_AndThePlayerReentersOnItsNextUpdate()
    {
        var player = Player(
            4f,
            WrapMode.Once,
            NewTrack(Plain, Clip("A", 0f, 2f)),
            NewTrack(Context, Clip("B", 0f, 3f))
        );
        player.Play();
        player.Tick(0.5f);

        ((IOnDisable)player).OnDisable();
        Assert.Equal(new[] { "enter A", "enter B", "exit A", "exit B" }, Transitions);
        Assert.Equal(PlaybackState.Playing, player.State);
        Assert.Empty(player.EnteredClips);

        player.Tick(0.25f);
        Assert.Equal(new[] { "enter A", "enter B", "exit A", "exit B", "enter A", "enter B" }, Transitions);
    }

    [Fact]
    public void Destroy_ExitsEveryClipAndThenReleasesTheBinderAssets()
    {
        var player = Player(4f, WrapMode.Once, NewTrack(AssetOwning, Clip("A", 0f, 2f)));
        player.Play();
        player.Tick(0.5f);

        ((IOnDestroy)player).OnDestroy();

        Assert.Equal(new[] { "binder 1 load", "binder 1 enter A", "binder 1 exit A", "binder 1 release" }, Transitions);
        Assert.Empty(player.EnteredClips);
    }

    // -----------------------------------------------------------------
    // Helpers
    // -----------------------------------------------------------------

    private IEnumerable<string> Transitions =>
        _log.Where(entry => !entry.StartsWith("evaluate ", StringComparison.Ordinal));

    private static IEnumerable<string> EnteredIds(TimelinePlayer player) =>
        player.EnteredClips.Select(clip => clip.Id.Value);

    private TimelineTrack NewTrack(TrackTypeId typeId, params TimelineClip[] clips)
    {
        var track = Track($"T{++_tracks}", typeId);
        foreach (var clip in clips)
            track.AddClip(clip);
        return track;
    }

    private static TimelinePlayer Player(float duration, WrapMode wrapMode, params TimelineTrack[] tracks)
    {
        var player = TimelineTestPlayers.Create(wrapMode: wrapMode);
        player.SetTimeline(Asset(duration, tracks), RootBindings());
        return player;
    }

    private sealed class RecordingBinder(List<string> log) : ITrackBinder
    {
        public void Evaluate(EntityRef entity, TimelineClip clip, float localTime, float normalizedTime) =>
            log.Add($"evaluate {clip.Id}");

        public void OnClipEnter(EntityRef entity, TimelineClip clip) => log.Add($"enter {clip.Id}");

        public void OnClipExit(EntityRef entity, TimelineClip clip) => log.Add($"exit {clip.Id}");
    }

    private sealed class RecordingContextBinder(List<string> log) : ITimelineContextTrackBinder
    {
        public void Evaluate(EntityRef entity, TimelineClip clip, float localTime, float normalizedTime) =>
            throw new InvalidOperationException("the player passes context binders the evaluation context");

        public void Evaluate(
            TimelineEvaluationContext context,
            TimelineClip clip,
            float localTime,
            float normalizedTime
        ) => log.Add($"evaluate {clip.Id}");

        public void OnClipEnter(TimelineEvaluationContext context, TimelineClip clip) => log.Add($"enter {clip.Id}");

        public void OnClipExit(TimelineEvaluationContext context, TimelineClip clip) => log.Add($"exit {clip.Id}");
    }

    private sealed class AssetOwningBinder(List<string> log, int serial) : ITrackBinder, ITrackAssetOwner
    {
        public void Evaluate(EntityRef entity, TimelineClip clip, float localTime, float normalizedTime) { }

        public void OnClipEnter(EntityRef entity, TimelineClip clip) => log.Add($"binder {serial} enter {clip.Id}");

        public void OnClipExit(EntityRef entity, TimelineClip clip) => log.Add($"binder {serial} exit {clip.Id}");

        void ITrackAssetOwner.LoadAssets(TimelineTrack track) => log.Add($"binder {serial} load");

        void ITrackAssetOwner.ReleaseAssets() => log.Add($"binder {serial} release");
    }
}
