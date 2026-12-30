using Acacia.Engine.Audio;
using Acacia.Engine.Timeline;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// The audio binder loads its track's sounds when a player assigns the timeline, keeps the
/// handles until the player replaces its binders or is destroyed, and starts an entered clip
/// once its sound is loaded, at the clip's local time.
/// </summary>
/// <remarks>
/// Engine tests have no live world, so no <see cref="AudioSource3D"/> exists: a recording output
/// stands in for the component lookup and the <c>SetSound</c>, <c>Play</c> and per-voice
/// <c>Stop</c> calls, and a test loader registered for <see cref="AudioClipAsset"/> serves the
/// sounds.
/// </remarks>
[Collection("ContinuationScheduler")]
public sealed class TimelineAudioTrackBinderTests : IDisposable
{
    private static readonly AssetId Door = AssetId.Parse("0f8e2d6c-51a4-4b7e-8c3d-9a1b2c3d4e5f");
    private static readonly AssetId Wind = AssetId.Parse("1a2b3c4d-5e6f-4a1b-8c2d-3e4f5a6b7c8d");
    private static readonly AssetId Rain = AssetId.Parse("2b3c4d5e-6f7a-4b2c-9d3e-4f5a6b7c8d9e");
    private static readonly Entity Speaker = new Entity(0x0000_0001_0000_0701);

    private readonly SoundLoader _loader = new();
    private readonly List<(Entity Entity, AssetId Sound, float StartTime)> _starts = new();
    private readonly List<float> _stops = new();
    private readonly List<AudioVoice> _stoppedVoices = new();

    public TimelineAudioTrackBinderTests()
    {
        ContinuationScheduler.Clear();
        TimelineRegistry.Reset();
        var output = new RecordingOutput(_starts, _stops, _stoppedVoices);
        TimelineRegistry.Register(BuiltinTrackTypeId.Audio.AsHandle(), () => new AudioTrackBinder(output));
        Assets.RegisterLoader(_loader);
    }

    public void Dispose()
    {
        Assets.UnregisterLoader<AudioClipAsset>();
        TimelineRegistry.ResetForPlayExit();
        ContinuationScheduler.Clear();
    }

    [Fact]
    public void SetTimeline_LoadsEachDistinctSoundOnce()
    {
        var player = Player(Cue("door", 0f, Door), Cue("wind", 1f, Wind), Cue("door-again", 2f, Door));
        Assert.Equal(new[] { $"load {Door}", $"load {Wind}" }, _loader.Log);

        player.Play();
        player.Tick(0.5f);
        player.Tick(1f);
        player.Tick(1f);

        Assert.Equal(new[] { $"load {Door}", $"load {Wind}" }, _loader.Log);
        Assert.Equal(new[] { Door, Wind, Door }, _starts.Select(start => start.Sound));
    }

    [Fact]
    public void LoadedSound_StartsInTheTickThatEntersItsClip_AtTheClipLocalTime()
    {
        var player = Player(Cue("door", 1f, Door, duration: 2f));
        player.Play();

        player.Tick(1.25f);
        Assert.Equal(new[] { (Speaker, Door, 0.25f) }, _starts);

        player.Tick(0.25f);
        player.Tick(2f);
        Assert.Single(_starts);
        Assert.Equal(new[] { 0.5f }, _stops);
    }

    [Fact]
    public void LoadingSound_StartsOnTheFirstEvaluationAfterItLoads_AtThatLocalTime()
    {
        _loader.Hold(Door);
        var player = Player(Cue("door", 1f, Door, duration: 2f));
        player.Play();

        player.Tick(1.25f);
        player.Tick(0.25f);
        Assert.Empty(_starts);

        _loader.Complete(Door);
        player.Tick(0.25f);

        Assert.Equal(new[] { (Speaker, Door, 0.75f) }, _starts);
    }

    [Fact]
    public void ClipThatExitsBeforeItsSoundLoads_NeverStarts()
    {
        _loader.Hold(Door);
        var door = Cue("door", 1f, Door, duration: 2f);
        var player = Player(door);
        player.Play();
        player.Tick(1.25f);
        player.Tick(2f);
        _loader.Complete(Door);

        // Only a start left pending would play on a later evaluation of the clip.
        player.Binders[0]!.Evaluate(Speaker, door, 0.5f, 0.25f);

        Assert.Empty(_starts);
        Assert.Empty(_stops);
    }

    [Fact]
    public void DestroyingThePlayer_StopsItsClipAndReleasesTheSounds()
    {
        _loader.Hold(Door);
        var door = Cue("door", 1f, Door, duration: 2f);
        var player = Player(door);
        player.Play();
        player.Tick(1.25f);

        ((IOnDestroy)player).OnDestroy();
        _loader.Complete(Door);
        player.Binders[0]!.Evaluate(Speaker, door, 0.5f, 0.25f);

        Assert.Empty(_starts);
        Assert.Empty(_stops);
        Assert.Equal(new[] { $"load {Door}", $"release {Door}" }, _loader.Log);
        Assert.Empty(player.EnteredClips);
    }

    [Theory]
    [InlineData(AssetState.Failed)]
    [InlineData(AssetState.Missing)]
    public void SoundThatDidNotLoad_ThrowsAtTheStartWithTheLoadError(AssetState state)
    {
        _loader.Fail(Door, state, "decoder rejected the file");
        var player = Player(Cue("door", 1f, Door));
        player.Play();
        player.Tick(0.5f);

        var error = Assert.Throws<InvalidOperationException>(() => player.Tick(0.75f));

        Assert.Contains(Door.ToString(), error.Message);
        Assert.Contains("decoder rejected the file", error.Message);
        Assert.Empty(_starts);
    }

    [Fact]
    public void UpdateLogsASoundThatDidNotLoadToTheConsoleAndPlaysOn()
    {
        var errors = new List<string>();
        TimelinePlayer.SetErrorSinkForTests(errors.Add);
        try
        {
            _loader.Fail(Door, AssetState.Failed, "decoder rejected the file");
            var player = Player(Cue("door", 0.5f, Door), Cue("wind", 1f, Wind));
            player.Play();

            // What Update runs once it finds the player alive.
            player.TickLoggingFailures(0.75f);
            var error = Assert.Single(errors);
            Assert.Contains(Door.ToString(), error);
            Assert.Contains("decoder rejected the file", error);
            Assert.Equal(0.75f, player.CurrentTime);

            player.TickLoggingFailures(0.75f);
            Assert.Single(errors);
            Assert.Equal((Speaker, Wind, 0.5f), Assert.Single(_starts));
        }
        finally
        {
            TimelinePlayer.SetErrorSinkForTests(null);
        }
    }

    [Fact]
    public void ReplacingTheTimeline_ReleasesTheOldSoundsAfterLoadingTheNewOnes()
    {
        var player = Player(Cue("door", 0f, Door), Cue("wind", 1f, Wind));

        player.SetTimeline(AudioTimeline(Cue("wind", 0f, Wind), Cue("rain", 1f, Rain)), RootBindings(Speaker));

        Assert.Equal(new[] { $"load {Door}", $"load {Wind}", $"load {Wind}", $"load {Rain}" }, _loader.Log.Take(4));
        Assert.Equal(new[] { $"release {Door}", $"release {Wind}" }.Order(), _loader.Log.Skip(4).Order());
    }

    [Fact]
    public void ReplayStopsOnlyOwnedVoicesAndResynchronizesAtFinalTime()
    {
        var a = Player(Cue("door", 0, Door, 3));
        var b = Player(Cue("wind", 0, Wind, 3));
        a.Play();
        b.Play();
        a.Tick(0.5f);
        b.Tick(0.5f);
        var checkpoint = TimelineCheckpoint.Capture(a);
        a.Tick(0.2f);
        Assert.Throws<InvalidOperationException>(() => checkpoint.Restore());
        using (checkpoint.BeginReplay(TimelineReplayPolicy.SuppressEvents))
        {
            Assert.Equal(new[] { new AudioVoice(1) }, _stoppedVoices);
            a.Tick(0.5f);
            b.Tick(0.5f);
            Assert.Equal(2, _starts.Count);
        }
        a.Tick(0.1f);
        Assert.Equal((Speaker, Door, 1.1f), _starts[^1]);
        a.Stop();
        Assert.Equal(new[] { new AudioVoice(1), new AudioVoice(3) }, _stoppedVoices);
        b.Stop();
        Assert.Equal(new AudioVoice(2), _stoppedVoices[^1]);
    }

    [Fact]
    public void PausedAudioCheckpointWaitsForNormalPlayingTick()
    {
        var player = Player(Cue("door", 0, Door, 3));
        player.Play();
        player.Tick(0.5f);
        player.Pause();
        var checkpoint = TimelineCheckpoint.Capture(player);
        player.Play();
        player.Tick(0.3f);
        using (checkpoint.BeginReplay(TimelineReplayPolicy.SuppressEvents))
            player.Tick(1);
        player.Tick(1);
        Assert.Single(_starts);
        player.Play();
        player.Tick(0);
        Assert.Equal((Speaker, Door, 0.5f), _starts[^1]);
    }

    [Fact]
    public void AudioThatFinishesLoadingDuringReplayStartsOnlyAfterReplay()
    {
        _loader.Hold(Door);
        var player = Player(Cue("door", 0, Door, 3));
        player.Play();
        player.Tick(0.5f);
        var checkpoint = TimelineCheckpoint.Capture(player);
        using (checkpoint.BeginReplay(TimelineReplayPolicy.SuppressEvents))
        {
            _loader.Complete(Door);
            player.Tick(0.5f);
            Assert.Empty(_starts);
        }
        player.Tick(0);
        Assert.Equal((Speaker, Door, 1f), Assert.Single(_starts));
    }

    private static TimelinePlayer Player(params TimelineAudioClip[] clips)
    {
        var player = TimelineTestPlayers.Create();
        player.SetTimeline(AudioTimeline(clips), RootBindings(Speaker));
        return player;
    }

    private static TimelineDefinition AudioTimeline(params TimelineAudioClip[] clips)
    {
        var track = Track("Cue", BuiltinTrackTypeId.Audio.AsHandle());
        foreach (var clip in clips)
            track.AddClip(clip);
        return Asset(4f, new[] { track });
    }

    private static TimelineAudioClip Cue(string id, float start, AssetId sound, float duration = 1f) =>
        new(new TimelineClipId(id), start, duration, AssetRef<AudioClipAsset>.From(sound)) { FadeOutSeconds = 0.5f };

    /// <summary>Records each start and numbers its voice in start order.</summary>
    private sealed class RecordingOutput(
        List<(Entity Entity, AssetId Sound, float StartTime)> starts,
        List<float> stops,
        List<AudioVoice> stoppedVoices
    ) : ITimelineAudioOutput
    {
        public void Validate(Entity target) { }

        public ITimelineAudioVoice Start(Entity target, AudioClipAsset sound, in AudioPlayOptions options)
        {
            starts.Add((target, sound.Id, options.StartTime ?? 0f));
            return new RecordedVoice(new AudioVoice((uint)starts.Count), stops, stoppedVoices);
        }
    }

    private sealed class RecordedVoice(AudioVoice voice, List<float> stops, List<AudioVoice> stoppedVoices)
        : ITimelineAudioVoice
    {
        public void Pause() { }

        public void Resume() { }

        public void Stop(float fadeSeconds)
        {
            stops.Add(fadeSeconds);
            stoppedVoices.Add(voice);
        }
    }

    /// <summary>Serves sounds that are loaded unless held or failed, and logs loads and releases.</summary>
    internal sealed class SoundLoader : IAssetLoader<AudioClipAsset>
    {
        private readonly Dictionary<AssetId, (AssetState State, string Error)> _notLoaded = new();
        private ulong _nextHandle;

        internal List<string> Log { get; } = new();

        internal void Hold(AssetId sound) => _notLoaded[sound] = (AssetState.Loading, "");

        internal void Complete(AssetId sound) => _notLoaded.Remove(sound);

        internal void Fail(AssetId sound, AssetState state, string error) => _notLoaded[sound] = (state, error);

        public AssetHandle<AudioClipAsset> Load(AssetRef<AudioClipAsset> asset)
        {
            Log.Add($"load {asset}");
            ulong handle = ++_nextHandle;
            return new AssetHandle<AudioClipAsset>(
                asset,
                handle,
                new AudioClipAsset(asset.Id, handle),
                release: _ =>
                {
                    Log.Add($"release {asset}");
                    return StatusCode.Ok;
                },
                state: () => _notLoaded.TryGetValue(asset.Id, out var entry) ? entry.State : AssetState.Loaded,
                progress: () => 1f,
                // Never null: a null error falls back to reading the fake handle natively.
                error: () => _notLoaded.TryGetValue(asset.Id, out var entry) ? entry.Error : ""
            );
        }

        public bool TryGetLoaded(
            AssetRef<AudioClipAsset> asset,
            [System.Diagnostics.CodeAnalysis.NotNullWhen(true)] out AssetHandle<AudioClipAsset>? handle
        )
        {
            if (_notLoaded.ContainsKey(asset.Id))
            {
                handle = null;
                return false;
            }
            handle = Load(asset);
            return true;
        }
    }
}
