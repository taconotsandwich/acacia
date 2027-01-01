using Acacia.Engine.CompilerServices;
using Acacia.Engine.Timeline;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class TimelineHotReloadTests : IDisposable
{
    private readonly Node _first = new(new Entity(0x100000811));
    private readonly Node _second = new(new Entity(0x100000812));
    private readonly PropertyTrackLamp _firstLamp = new() { Intensity = 3f };
    private readonly PropertyTrackLamp _secondLamp = new() { Intensity = 5f };
    private readonly List<string> _errors = new();
    private readonly List<TimelinePlayer> _players = new();

    public TimelineHotReloadTests()
    {
        TimelineRegistry.ResetForPlayExit();
        TimelineBlendCoordinator.ResetForTests();
        DataBridge.ClearCache();
        TimelinePlayer.SetErrorSinkForTests(_errors.Add);
        PropertyTrackLamps.Placed[_first.Entity] = _firstLamp;
        PropertyTrackLamps.Placed[_second.Entity] = _secondLamp;
    }

    public void Dispose()
    {
        foreach (var player in _players)
            ((IOnDestroy)player).OnDestroy();
        PropertyTrackLamps.Placed.Remove(_first.Entity);
        PropertyTrackLamps.Placed.Remove(_second.Entity);
        TimelinePlayer.SetErrorSinkForTests(null);
        TimelineBlendCoordinator.ResetForTests();
        DataBridge.ClearCache();
        TimelineRegistry.ResetForPlayExit();
    }

    [Fact]
    public void Reload_RebindsNewSlotsRestoresOldPropertiesAndKeepsTheHead()
    {
        var (id, player) = Play();
        Reload(id, Document("20.0", "Other"));

        Frame(player, 0.25f);

        Assert.Same(((TimelineAsset)DataBridge.GetCached(id)!).Timeline, player.Timeline);
        Assert.Equal(0.5f, player.CurrentTime);
        Assert.Equal(TimelinePlaybackState.Playing, player.State);
        Assert.Equal(3f, _firstLamp.Intensity);
        Assert.Equal(20f, _secondLamp.Intensity);
        Assert.Empty(_errors);
        player.Stop();
        Assert.Equal(5f, _secondLamp.Intensity);
    }

    [Fact]
    public void Reload_WhilePausedReleasesOldContributionsWithoutRestartingPlayback()
    {
        var (id, player) = Play();
        player.Pause();
        Reload(id, Document("20.0"));

        Frame(player, 0.25f);

        Assert.Equal(TimelinePlaybackState.Paused, player.State);
        Assert.Equal(0.25f, player.CurrentTime);
        Assert.Equal(3f, _firstLamp.Intensity);
        player.Play();
        Frame(player, 0.25f);
        Assert.Equal(20f, _firstLamp.Intensity);
    }

    [Fact]
    public void Reload_WithMissingBindingStopsAndReportsTheFailureOnce()
    {
        var (id, player) = Play();
        Reload(id, Document("20.0", "Missing"));

        Frame(player, 0.25f);
        Frame(player, 0.25f);

        Assert.Equal(TimelinePlaybackState.Stopped, player.State);
        Assert.Equal(3f, _firstLamp.Intensity);
        Assert.Equal("MissingBinding", Assert.Single(player.StartDiagnostics).Code);
        Assert.Single(_errors);
    }

    [Fact]
    public void MalformedReload_LeavesThePlayingTimelineUnchanged()
    {
        var (id, player) = Play();
        var previous = player.Timeline;
        Assert.Throws<FormatException>(() => Reload(id, Document("\"not a float\"")));

        Frame(player, 0.25f);

        Assert.Same(previous, player.Timeline);
        Assert.Equal(0.5f, player.CurrentTime);
        Assert.Equal(10f, _firstLamp.Intensity);
    }

    [Fact]
    public void Reload_WhenOldExitThrowsStillValidatesAndStopsAnInvalidReplacement()
    {
        TimelineRegistry.Register(LampIntensityTrack.AcaciaTrackTypeId, () => new FailingExitBinder());
        var (id, player) = Play();
        Reload(id, Document("20.0", "Missing"));

        var error = Assert.Throws<InvalidOperationException>(() => Frame(player, 0.25f));

        Assert.Equal("old clip exit failed", error.Message);
        Assert.Equal(TimelinePlaybackState.Stopped, player.State);
        Assert.Equal(3f, _firstLamp.Intensity);
        Assert.Empty(player.EnteredClips);
        Assert.Equal("MissingBinding", Assert.Single(player.StartDiagnostics).Code);
        Frame(player, 0.25f);
        Assert.Single(_errors);
    }

    [Fact]
    public void Reload_WhenTheNewFactoryThrowsStopsWithoutRetryingEachFrame()
    {
        var (id, player) = Play();
        TimelineRegistry.Register(LampIntensityTrack.AcaciaTrackTypeId, () =>
            throw new InvalidOperationException("factory failed")
        );
        Reload(id, Document("20.0"));

        var error = Assert.Throws<InvalidOperationException>(() => Frame(player, 0.25f));

        Assert.Equal("factory failed", error.Message);
        Assert.Equal(TimelinePlaybackState.Stopped, player.State);
        Assert.Equal(3f, _firstLamp.Intensity);
        Assert.Empty(player.EnteredClips);
        Frame(player, 0.25f);
    }

    [Fact]
    public void CodeAssignment_DetachesFromTheAuthoredReloadSource()
    {
        var (id, player) = Play();
        var replacement = new TimelineDefinition(TimelineDefinition.SchemaId, 2f, [], []);
        player.SetTimeline(replacement, new TimelineBindingSet());
        Reload(id, Document("20.0"));

        Frame(player, 0.25f);

        Assert.Same(replacement, player.Timeline);
        Assert.Equal(3f, _firstLamp.Intensity);
    }

    private (AssetId, TimelinePlayer) Play()
    {
        AssetId id = TimelineAuthoredDocuments.Cache(Document("10.0"));
        var player = TimelineTestPlayers.Create();
        _players.Add(player);
        player.TimelineAssetRef = AssetRef<TimelineAsset>.From(id);
        player.PlayOnStart = true;
        player.StartWithAssignments(
            new Dictionary<string, Node?> { ["Lamp"] = _first, ["Other"] = _second },
            null,
            null,
            null
        );
        Assert.Empty(_errors);
        Frame(player, 0.25f);
        Assert.Equal(10f, _firstLamp.Intensity);
        return (id, player);
    }

    private static string Document(string value, string binding = "Lamp") =>
        TimelineAuthoredDocuments
            .OneKeyframe(LampIntensityTrack.AcaciaTrackTypeName, value)
            .Replace("\"Lamp\"", $"\"{binding}\"", StringComparison.Ordinal);

    private static void Reload(AssetId id, string document) =>
        Assert.Equal(0, DataBridge.ReloadCachedDataAsset(id, TimelineAuthoredDocuments.Bake(document)));

    private static void Frame(TimelinePlayer player, float delta)
    {
        player.Tick(delta);
        ((ILateUpdate)player).LateUpdate();
    }

    private sealed class FailingExitBinder : ITrackBinder<float>
    {
        private readonly ITrackBinder<float> _inner = new LampIntensityTrack();

        public string PropertyPath => _inner.PropertyPath;

        public void Apply(Entity entity, float value) => _inner.Apply(entity, value);

        public bool TryRead(Entity entity, out float value) => _inner.TryRead(entity, out value);

        public void Evaluate(Entity entity, TimelineClip clip, float localTime, float normalizedTime) =>
            _inner.Evaluate(entity, clip, localTime, normalizedTime);

        public void OnClipExit(Entity entity, TimelineClip clip) =>
            throw new InvalidOperationException("old clip exit failed");
    }
}
