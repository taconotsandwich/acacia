using Acacia.Engine.CompilerServices;
using Acacia.Engine.Curves;
using Acacia.Engine.Timeline;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// A property a timeline drives gets back the value it had before the first player claimed it
/// once the last player driving it lets go: by stopping, being disabled or destroyed, replacing
/// its timeline, or ticking without posting it. A finished or paused player keeps driving it.
/// </summary>
public sealed class TimelinePropertyRestoreTests : IDisposable
{
    private const string IntensityPath = "Lamp.Intensity";
    private static readonly Entity Lamp = new Entity(0x0000_0001_0000_0901);
    private static readonly TrackTypeId IntensityTypeId = new(90301);
    private static readonly TrackTypeId LevelTypeId = new(90302);
    private static readonly TrackTypeId WriteOnlyTypeId = new(90303);

    private readonly Dictionary<Entity, float> _intensity = new() { [Lamp] = 3f };
    private readonly Dictionary<Entity, int> _level = new() { [Lamp] = 1 };

    public TimelinePropertyRestoreTests()
    {
        TimelineBlendCoordinator.ResetForTests();
        TimelineRegistry.Reset();
        TimelineRegistry.Register(IntensityTypeId, () => new TimelineStoreBinder<float>(IntensityPath, _intensity));
        TimelineRegistry.Register(LevelTypeId, () => new TimelineStoreBinder<int>("Lamp.Level", _level));
        TimelineRegistry.Register(WriteOnlyTypeId, () => new WriteOnlyBinder(_intensity));
    }

    public void Dispose()
    {
        TimelineBlendCoordinator.ResetForTests();
        TimelineRegistry.ResetForPlayExit();
    }

    [Fact]
    public void Stop_RestoresTheValueTheOnlyPlayerFound()
    {
        var player = Play(IntensityTrack(10f));
        Frame(0.5f, player);
        Assert.Equal(10f, _intensity[Lamp]);

        player.Stop();

        Assert.Equal(3f, _intensity[Lamp]);
    }

    [Fact]
    public void TwoPlayers_RestoreOnlyWhenTheLastOneReleases()
    {
        var first = Play(IntensityTrack(10f));
        var second = Play(IntensityTrack(20f));
        Frame(0.5f, first, second);
        Assert.Equal(15f, _intensity[Lamp]);

        first.Stop();
        Assert.Equal(15f, _intensity[Lamp]);
        Frame(0.5f, second);
        Assert.Equal(20f, _intensity[Lamp]);
        second.Stop();

        Assert.Equal(3f, _intensity[Lamp]);
    }

    [Fact]
    public void FinishedOnceTimeline_HoldsItsLastValueUntilStop()
    {
        var player = Play(Asset(1f, new[] { IntensityTrack(10f, start: 0f, duration: 1f) }));
        Frame(0.5f, player);
        // The head finishes at 1, where the clip has ended and posts nothing.
        Frame(0.5f, player);

        Assert.Equal(TimelinePlaybackState.Stopped, player.State);
        Assert.Equal(10f, _intensity[Lamp]);
        player.Stop();
        Assert.Equal(3f, _intensity[Lamp]);
    }

    [Fact]
    public void FinishingTick_RestoresEarlierClipsButHoldsClipsEndingWithTheTimeline()
    {
        var level = Track("level", LevelTypeId);
        level.AddClip(CurveClip("level", 0f, 2f, Constant(4, CurveInterpolation.Step)));
        var player = Play(Asset(2f, new[] { IntensityTrack(10f, duration: 1f), level }));
        Frame(0.5f, player);
        Assert.Equal(10f, _intensity[Lamp]);
        Assert.Equal(4, _level[Lamp]);

        Frame(2f, player);

        Assert.Equal(TimelinePlaybackState.Stopped, player.State);
        Assert.Equal(3f, _intensity[Lamp]);
        Assert.Equal(4, _level[Lamp]);
        player.Stop();
        Assert.Equal(1, _level[Lamp]);
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public void FinishingTick_DoesNotHoldAMutedOrZeroWeightProperty(bool mute)
    {
        var track = IntensityTrack(10f);
        var player = Play(Asset(2f, new[] { track }));
        Frame(0.5f, player);
        if (mute)
            track.Muted = true;
        else
            player.Weight = 0f;

        Frame(2f, player);

        Assert.Equal(3f, _intensity[Lamp]);
    }

    [Fact]
    public void FinishingTick_HoldsAnEarlierClipWithPostExtrapolation()
    {
        var track = IntensityTrack(10f, duration: 1f);
        track.Clips[0].PostExtrapolation = CurveExtrapolation.Clamp;
        var player = Play(Asset(2f, new[] { track }));
        Frame(0.5f, player);

        Frame(2f, player);

        Assert.Equal(10f, _intensity[Lamp]);
        player.Stop();
        Assert.Equal(3f, _intensity[Lamp]);
    }

    [Fact]
    public void PausedPlayer_HoldsItsValueUntilStop()
    {
        var player = Play(IntensityTrack(10f));
        Frame(0.5f, player);
        player.Pause();
        Frame(0.5f, player);

        Assert.Equal(10f, _intensity[Lamp]);
        player.Stop();
        Assert.Equal(3f, _intensity[Lamp]);
    }

    [Fact]
    public void SeekingOutOfAClipWithoutExtrapolation_RestoresAtThatTick()
    {
        var player = Play(IntensityTrack(10f, start: 1f, duration: 1f));
        player.Seek(1.5f);
        Frame(0f, player);
        Assert.Equal(10f, _intensity[Lamp]);

        player.Seek(3f);
        player.Tick(0f);

        Assert.Equal(3f, _intensity[Lamp]);
    }

    [Fact]
    public void SeekingBackIntoTheClip_CapturesTheOriginalAgain()
    {
        var player = Play(IntensityTrack(10f, start: 1f, duration: 1f));
        player.Seek(1.5f);
        Frame(0f, player);
        player.Seek(3f);
        Frame(0f, player);
        // Something else writes the property while no timeline drives it.
        _intensity[Lamp] = 5f;

        player.Seek(1.5f);
        Frame(0f, player);
        Assert.Equal(10f, _intensity[Lamp]);
        player.Stop();

        Assert.Equal(5f, _intensity[Lamp]);
    }

    [Fact]
    public void StopAfterTheTickInTheSameFrame_LeavesTheOriginalAfterTheFlush()
    {
        var player = Play(IntensityTrack(10f));
        Frame(0.5f, player);

        player.Tick(0.5f);
        player.Stop();
        ((ILateUpdate)player).LateUpdate();

        Assert.Equal(3f, _intensity[Lamp]);
    }

    [Theory]
    [InlineData(nameof(TimelinePlayer.Stop))]
    [InlineData(nameof(IOnDisable.OnDisable))]
    [InlineData(nameof(IOnDestroy.OnDestroy))]
    [InlineData(nameof(TimelinePlayer.SetTimeline))]
    public void ReleasingEveryProperty_RestoresWithoutALaterFlush(string release)
    {
        var player = Play(IntensityTrack(10f));
        Frame(0.5f, player);

        switch (release)
        {
            case nameof(TimelinePlayer.Stop):
                player.Stop();
                break;
            case nameof(IOnDisable.OnDisable):
                ((IOnDisable)player).OnDisable();
                break;
            case nameof(IOnDestroy.OnDestroy):
                ((IOnDestroy)player).OnDestroy();
                break;
            default:
                player.SetTimeline(Asset(4f), RootBindings(Lamp));
                break;
        }

        Assert.Equal(3f, _intensity[Lamp]);
    }

    [Fact]
    public void PlayerClaimingAfterARestoreInTheSameFrame_CapturesTheOriginal()
    {
        var first = Play(IntensityTrack(10f));
        var second = Play(IntensityTrack(20f));
        Frame(0.5f, first);

        first.Tick(0.5f);
        first.Stop();
        second.Tick(0.5f);
        ((ILateUpdate)second).LateUpdate();
        Assert.Equal(20f, _intensity[Lamp]);
        second.Stop();

        Assert.Equal(3f, _intensity[Lamp]);
    }

    [Fact]
    public void CallbackStoppingThePlayerMidTick_LeavesItOwningNothing()
    {
        var player = Play(Asset(4f, new[] { IntensityTrack(10f) }, markers: new[] { Marker("stop", 0.25f) }));
        player.Marker += _ => player.Stop();
        Frame(0.125f, player);
        Assert.Equal(10f, _intensity[Lamp]);

        // The callback stops the player at 0.25, and the rest of the tick still posts.
        Frame(0.25f, player);
        Assert.Equal(TimelinePlaybackState.Stopped, player.State);
        Assert.Equal(3f, _intensity[Lamp]);
        _intensity[Lamp] = 7f;
        player.Stop();

        Assert.Equal(7f, _intensity[Lamp]);
    }

    [Fact]
    public void BinderWithoutTryRead_KeepsItsLastValueAfterStop()
    {
        var track = Track("intensity", WriteOnlyTypeId);
        track.AddClip(CurveClip("glow", 0f, 2f, Constant(10f, CurveInterpolation.Linear)));
        var player = Play(track);
        Frame(0.5f, player);

        player.Stop();

        Assert.Equal(10f, _intensity[Lamp]);
    }

    [Fact]
    public void DiscreteTrack_RestoresItsOriginalOnStop()
    {
        var track = Track("level", LevelTypeId);
        track.AddClip(CurveClip("level", 0f, 2f, Constant(4, CurveInterpolation.Step)));
        var player = Play(track);
        Frame(0.5f, player);
        Assert.Equal(4, _level[Lamp]);

        player.Stop();

        Assert.Equal(1, _level[Lamp]);
    }

    // -----------------------------------------------------------------
    // Helpers
    // -----------------------------------------------------------------

    private static TimelineTrack IntensityTrack(float value, float start = 0f, float duration = 2f)
    {
        var track = Track("intensity", IntensityTypeId);
        track.AddClip(CurveClip("glow", start, duration, Constant(value, CurveInterpolation.Linear)));
        return track;
    }

    private static Curve<T> Constant<T>(T value, CurveInterpolation interpolation) =>
        new(new[] { new CurveKey<T>(0f, value) }, interpolation);

    private static TimelinePlayer Play(TimelineTrack track) => Play(Asset(4f, new[] { track }));

    private static TimelinePlayer Play(TimelineDefinition asset)
    {
        var player = TimelineTestPlayers.Create();
        player.SetTimeline(asset, RootBindings(Lamp));
        player.Play();
        return player;
    }

    /// <summary>Tick every player in order, then flush the frame's posts once.</summary>
    private static void Frame(float delta, params TimelinePlayer[] players)
    {
        foreach (var player in players)
            player.Tick(delta);
        ((ILateUpdate)players[0]).LateUpdate();
    }

    private sealed class WriteOnlyBinder(Dictionary<Entity, float> store) : ITrackBinder<float>
    {
        public string PropertyPath => IntensityPath;

        public void Evaluate(Entity entity, TimelineClip clip, float localTime, float normalizedTime) { }

        public void Apply(Entity entity, float value) => store[entity] = value;
    }
}
