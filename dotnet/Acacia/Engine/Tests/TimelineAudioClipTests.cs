using Acacia.Engine.Animation;
using Acacia.Engine.Audio;
using Acacia.Engine.Timeline;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Tests for <see cref="TimelineAudioClip"/> and its binder. Each one drives a real
/// <see cref="TimelinePlayer"/> and the real <see cref="ContinuationScheduler"/>. Only the voice
/// is a recording stand-in, because this suite has no audio world, so these prove which voice is
/// told what and at which clip offset, not what the mixer rendered. A test loader serves every
/// sound as loaded.
/// </summary>
[Collection("ContinuationScheduler")]
public sealed class TimelineAudioClipTests : IDisposable
{
    private static readonly Entity Target = new Entity(1);
    private readonly RecordingOutput _output = new();

    public TimelineAudioClipTests()
    {
        ContinuationScheduler.Clear();
        TimelineRegistry.Reset();
        TimelineRegistry.Register(BuiltinTrackTypeId.Audio.AsHandle(), () => new AudioTrackBinder(_output));
        Assets.RegisterLoader(new TimelineAudioTrackBinderTests.SoundLoader());
    }

    public void Dispose()
    {
        Assets.UnregisterLoader<AudioClipAsset>();
        TimelineRegistry.ResetForPlayExit();
        ContinuationScheduler.Clear();
    }

    [Fact]
    public void TimelineAudioClip_StoresTimingAndSoundReference()
    {
        var asset = AssetRef<AudioClipAsset>.From(AssetId.FromStableName("audio:cue"));
        var clip = new TimelineAudioClip(new TimelineClipId("cue"), startTime: 1f, duration: 4f, asset);

        Assert.Equal(new TimelineClipId("cue"), clip.Id);
        Assert.Equal(1f, clip.StartTime);
        Assert.Equal(4f, clip.Duration);
        Assert.Equal(asset, clip.Sound);
        Assert.Equal(0f, clip.FadeOutSeconds);
    }

    [Fact]
    public void TimelineAudioClip_FadeOutSeconds_IsSettable()
    {
        var clip = new TimelineAudioClip(new TimelineClipId("cue"), 0f, 2f, AssetRef<AudioClipAsset>.Empty)
        {
            FadeOutSeconds = 0.25f,
        };
        Assert.Equal(0.25f, clip.FadeOutSeconds);
    }

    [Fact]
    public void EmptySoundReference_PlaysNothingAndLeavesTheTrackPlaying()
    {
        // A clip made in the editor has no sound until one is picked.
        var track = AudioTrack("music");
        track.AddClip(new TimelineAudioClip(new TimelineClipId("new"), 0f, 1f, AssetRef<AudioClipAsset>.Empty));
        track.AddClip(Sound("cue", 1f, 1f));
        var player = Playing(new[] { track }, 4f);

        player.Tick(0.5f);
        Assert.Empty(_output.Voices);

        player.Tick(0.75f);
        var voice = Assert.Single(_output.Voices);
        Assert.Equal(0.25f, voice.StartTime);
    }

    [Fact]
    public void UnassignedEntity_Throws()
    {
        var track = AudioTrack("music");
        track.AddClip(Sound("cue", 0f, 1f));
        var player = Playing(new[] { track }, 4f, entity: new Entity());

        Assert.Throws<InvalidOperationException>(() => player.Tick(0.1f));
    }

    [Fact]
    public void NonAudioClipKind_Throws()
    {
        var track = AudioTrack("music");
        track.AddClip(Clip("not-audio", 0f, 1f));
        var player = Playing(new[] { track }, 4f);

        Assert.Throws<ArgumentException>(() => player.Tick(0.1f));
        Assert.Throws<ArgumentException>(() =>
            new AudioTrackBinder().Evaluate(new Entity(), Clip("not-audio", 0f, 1f), 0f, 0f)
        );
    }

    [Fact]
    public void Entering_StartsOneVoiceAtTheOffsetTheHeadReached()
    {
        var player = Single(out _);

        player.Tick(1.25f);
        player.Tick(0.25f);
        player.Tick(0.25f);

        var voice = Assert.Single(_output.Voices);
        Assert.Equal(0.25f, voice.StartTime);
        Assert.Equal(Target, voice.Target);
        Assert.Equal(0, voice.Pauses);
        Assert.Empty(voice.Stops);
    }

    [Fact]
    public void Exit_StopsWithTheClipsFade()
    {
        var player = Single(out var clip);
        clip.FadeOutSeconds = 0.25f;

        player.Tick(1.5f);
        player.Tick(2f);

        var voice = Assert.Single(_output.Voices);
        Assert.Equal(new[] { 0.25f }, voice.Stops);
    }

    [Fact]
    public void SeekIntoTheMiddleOfAClip_StartsAtThatOffset()
    {
        var player = Single(out _);

        player.Seek(2f);
        player.Tick(0.25f);

        var voice = Assert.Single(_output.Voices);
        Assert.Equal(1.25f, voice.StartTime);
        Assert.Empty(voice.Stops);
    }

    [Fact]
    public void SeekWithinAClip_ReplacesTheVoiceAtOnce()
    {
        var player = Single(out var clip);
        clip.FadeOutSeconds = 0.25f;

        player.Tick(1.5f);
        player.Seek(2.5f);
        player.Tick(0.25f);

        Assert.Equal(2, _output.Voices.Count);
        Assert.Equal(new[] { 0f }, _output.Voices[0].Stops);
        Assert.Equal(1.75f, _output.Voices[1].StartTime);
        Assert.Empty(_output.Voices[1].Stops);
    }

    [Fact]
    public void SeekOutOfAClip_StopsItsVoiceWithinAFrame()
    {
        var player = Single(out var clip);
        clip.FadeOutSeconds = 0.25f;

        player.Tick(1.5f);
        player.Seek(3.5f);
        ContinuationScheduler.Tick();

        Assert.Equal(new[] { 0.25f }, Assert.Single(_output.Voices).Stops);
    }

    [Fact]
    public void PauseAndResume_HoldTheSameVoice()
    {
        var player = Single(out _);

        player.Tick(1.5f);
        player.Pause();
        ContinuationScheduler.Tick();
        ContinuationScheduler.Tick();
        player.Tick(1f);

        var voice = Assert.Single(_output.Voices);
        Assert.Equal(1, voice.Pauses);
        Assert.Equal(0, voice.Resumes);

        player.Play();
        player.Tick(0.25f);
        player.Tick(0.25f);

        Assert.Same(voice, Assert.Single(_output.Voices));
        Assert.Equal(1, voice.Resumes);
        Assert.Empty(voice.Stops);
    }

    [Fact]
    public void SeekWhilePaused_RestartsAtTheNewOffsetOnResume()
    {
        var player = Single(out _);

        player.Tick(1.5f);
        player.Pause();
        ContinuationScheduler.Tick();
        player.Seek(2.5f);
        ContinuationScheduler.Tick();
        Assert.Empty(_output.Voices[0].Stops);

        player.Play();
        player.Tick(0.25f);

        Assert.Equal(new[] { 0f }, _output.Voices[0].Stops);
        Assert.Equal(1.75f, _output.Voices[1].StartTime);
        Assert.Equal(0, _output.Voices[1].Pauses);
    }

    [Fact]
    public void SeekOutWhilePaused_StopsWithoutWaitingForResume()
    {
        var player = Single(out _);

        player.Tick(1.5f);
        player.Pause();
        ContinuationScheduler.Tick();
        player.Seek(3.5f);
        ContinuationScheduler.Tick();

        Assert.Single(Assert.Single(_output.Voices).Stops);
    }

    [Fact]
    public void Stop_StopsTheVoiceAndPlayStartsANewOne()
    {
        var player = Single(out _);

        player.Tick(1.5f);
        player.Stop();
        ContinuationScheduler.Tick();
        Assert.Single(Assert.Single(_output.Voices).Stops);

        player.Play();
        player.Tick(1.5f);
        Assert.Equal(2, _output.Voices.Count);
        Assert.Equal(0.5f, _output.Voices[1].StartTime);
    }

    [Fact]
    public void LoopWrap_RestartsAClipFromTheOffsetPastTheBoundary()
    {
        var track = AudioTrack("music");
        track.AddClip(Sound("cue", 0f, 2f));
        var player = Playing(new[] { track }, 4f, LoopMode.Loop);

        player.Tick(1f);
        player.Tick(3.5f);

        Assert.Equal(2, _output.Voices.Count);
        Assert.Single(_output.Voices[0].Stops);
        Assert.Equal(0.5f, _output.Voices[1].StartTime);
        Assert.Empty(_output.Voices[1].Stops);
    }

    [Fact]
    public void LoopWrapLandingExactlyOnTheBoundary_RestartsAClipThatFillsTheTimeline()
    {
        var track = AudioTrack("music");
        track.AddClip(Sound("cue", 0f, 4f));
        var player = Playing(new[] { track }, 4f, LoopMode.Loop);

        player.Tick(3f);
        player.Tick(1f);
        player.Tick(0.5f);

        Assert.Equal(2, _output.Voices.Count);
        Assert.Single(_output.Voices[0].Stops);
        Assert.Equal(0f, _output.Voices[1].StartTime);
        Assert.Empty(_output.Voices[1].Stops);
    }

    [Fact]
    public void LoopWrap_RestartsAClipThatRunsPastTheTimelineEnd()
    {
        var track = AudioTrack("music");
        track.AddClip(Sound("cue", 0f, 8f));
        var player = Playing(new[] { track }, 4f, LoopMode.Loop);

        player.Tick(3f);
        player.Tick(1f);
        player.Tick(0.5f);

        Assert.Equal(2, _output.Voices.Count);
        Assert.Equal(new[] { 0f }, _output.Voices[0].Stops);
        Assert.Equal(0f, _output.Voices[1].StartTime);
    }

    [Fact]
    public void LoopWrap_StopsAClipThatRunsPastTheTimelineEndAndStartsLater()
    {
        var track = AudioTrack("music");
        track.AddClip(Sound("cue", 3f, 8f));
        var player = Playing(new[] { track }, 4f, LoopMode.Loop);

        player.Tick(3.5f);
        player.Tick(1f);
        ContinuationScheduler.Tick();

        Assert.Single(Assert.Single(_output.Voices).Stops);
    }

    [Fact]
    public void OverlappingClipsOnATrack_OwnSeparateVoices()
    {
        var track = AudioTrack("music");
        track.AddClip(Sound("first", 0f, 2f));
        track.AddClip(Sound("second", 1f, 2f));
        var player = Playing(new[] { track }, 4f);

        player.Tick(0.5f);
        player.Tick(1f);
        Assert.Equal(2, _output.Voices.Count);
        Assert.Equal(0.5f, _output.Voices[1].StartTime);

        player.Tick(1f);

        Assert.Single(_output.Voices[0].Stops);
        Assert.Empty(_output.Voices[1].Stops);
    }

    [Fact]
    public void MutingOneTrack_LeavesTheOtherTracksVoiceAlone()
    {
        var music = AudioTrack("music");
        music.AddClip(Sound("music-cue", 0f, 4f));
        var ambience = AudioTrack("ambience");
        ambience.AddClip(Sound("ambience-cue", 0f, 4f));
        var player = Playing(new[] { music, ambience }, 4f);

        player.Tick(0.5f);
        Assert.Equal(2, _output.Voices.Count);

        music.Muted = true;
        player.Tick(0.5f);
        ContinuationScheduler.Tick();
        player.Tick(0.5f);

        var (musicVoice, ambienceVoice) = (_output.Voices[0], _output.Voices[1]);
        Assert.Single(musicVoice.Stops);
        Assert.Empty(ambienceVoice.Stops);
        Assert.Equal(0, ambienceVoice.Pauses);

        music.Muted = false;
        player.Tick(0.5f);

        Assert.Equal(3, _output.Voices.Count);
        Assert.Equal(2f, _output.Voices[2].StartTime);
        Assert.Empty(ambienceVoice.Stops);
    }

    [Fact]
    public void TwoPlayersOfOneAsset_DoNotShareVoices()
    {
        var track = AudioTrack("music");
        track.AddClip(Sound("cue", 0f, 4f));
        var asset = Asset(4f, new[] { track });
        var first = Playing(asset);
        var second = Playing(asset);

        first.Tick(0.5f);
        second.Tick(1f);
        Assert.Equal(2, _output.Voices.Count);

        first.Stop();
        ContinuationScheduler.Tick();

        Assert.Single(_output.Voices[0].Stops);
        Assert.Empty(_output.Voices[1].Stops);
    }

    [Fact]
    public void FinishingPastAClipThatRunsPastTheEnd_StopsItsVoice()
    {
        var track = AudioTrack("music");
        track.AddClip(Sound("cue", 0f, 8f));
        var player = Playing(new[] { track }, 4f);

        player.Tick(1f);
        player.Tick(4f);
        // Finishing exits every entered clip, so the stop lands in the finishing tick, once.
        Assert.Single(_output.Voices[0].Stops);
        ContinuationScheduler.Tick();

        Assert.Single(Assert.Single(_output.Voices).Stops);
    }

    [Fact]
    public void SwappingTheTimeline_StopsTheOldTimelinesVoice()
    {
        var player = Single(out _);

        player.Tick(1.5f);
        player.SetTimeline(Asset(4f), RootBindings(Target));
        ContinuationScheduler.Tick();

        Assert.Single(Assert.Single(_output.Voices).Stops);
    }

    [Fact]
    public void SpeedZero_HoldsTheVoiceUntilTheHeadMovesAgain()
    {
        var player = Single(out _);

        player.Tick(1.5f);
        player.Speed = 0f;
        player.Tick(0.25f);
        player.Tick(0.25f);

        var voice = Assert.Single(_output.Voices);
        Assert.Equal(1, voice.Pauses);

        player.Speed = 1f;
        player.Tick(0.25f);

        Assert.Same(voice, Assert.Single(_output.Voices));
        Assert.Equal(1, voice.Resumes);
    }

    [Fact]
    public void RunningBackwards_IsSilentUntilForwardAgain()
    {
        var player = Single(out _);
        player.LoopMode = LoopMode.PingPong;
        float end = player.Duration;

        player.Tick(1.5f);
        player.Tick(end - 1.5f);
        int voices = _output.Voices.Count;
        player.Tick(end - 1.5f);
        Assert.Equal(1.5f, player.CurrentTime, 4);
        Assert.Equal(voices, _output.Voices.Count);
        Assert.All(_output.Voices, voice => Assert.NotEmpty(voice.Stops));

        player.Tick(1.5f);
        player.Tick(1.5f);
        Assert.Equal(voices + 1, _output.Voices.Count);
    }

    [Fact]
    public void ChangingSpeed_RestartsAtTheNewRate()
    {
        var player = Single(out _);

        player.Tick(1.5f);
        Assert.Null(_output.Voices[0].Rate);

        player.Speed = 2f;
        player.Tick(0.25f);

        Assert.Equal(new[] { 0f }, _output.Voices[0].Stops);
        Assert.Equal(1f, _output.Voices[1].StartTime);
        Assert.Equal(2f, _output.Voices[1].Rate);
    }

    [Fact]
    public void ClipSpeed_ScalesTheStartOffsetAndRate()
    {
        var track = AudioTrack("music");
        var clip = Sound("cue", 1f, 2f);
        clip.SpeedMultiplier = 2f;
        track.AddClip(clip);
        var player = Playing(new[] { track }, 4f);

        player.Tick(1.5f);

        var voice = Assert.Single(_output.Voices);
        Assert.Equal(1f, voice.StartTime);
        Assert.Equal(2f, voice.Rate);
    }

    [Fact]
    public void AFadeTheLoaderLetThrough_StopsWithoutOne()
    {
        var player = Single(out var clip);
        clip.FadeOutSeconds = -1f;

        player.Tick(1.5f);
        player.Stop();
        ContinuationScheduler.Tick();

        Assert.Equal(new[] { 0f }, Assert.Single(_output.Voices).Stops);
    }

    private TimelinePlayer Single(out TimelineAudioClip clip)
    {
        var track = AudioTrack("music");
        clip = Sound("cue", 1f, 2f);
        track.AddClip(clip);
        return Playing(new[] { track }, 4f);
    }

    private static TimelineTrack AudioTrack(string id) => Track(id, BuiltinTrackTypeId.Audio.AsHandle());

    private static TimelineAudioClip Sound(string id, float start, float duration) =>
        new(
            new TimelineClipId(id),
            start,
            duration,
            AssetRef<AudioClipAsset>.From(AssetId.FromStableName($"audio:{id}"))
        );

    private static TimelinePlayer Playing(
        IEnumerable<TimelineTrack> tracks,
        float duration,
        LoopMode wrap = LoopMode.Once,
        Entity? entity = null
    ) => Playing(Asset(duration, tracks), wrap, entity);

    private static TimelinePlayer Playing(
        TimelineDefinition asset,
        LoopMode wrap = LoopMode.Once,
        Entity? entity = null
    )
    {
        var player = TimelineTestPlayers.Create(wrap);
        player.SetTimeline(asset, RootBindings(entity ?? Target));
        player.Play();
        return player;
    }

    private sealed class RecordingOutput : ITimelineAudioOutput
    {
        public List<RecordedVoice> Voices { get; } = new();

        public void Validate(Entity target) { }

        public ITimelineAudioVoice Start(Entity target, AudioClipAsset sound, in AudioPlayOptions options)
        {
            var voice = new RecordedVoice(target, options.StartTime, options.PlaybackRate);
            Voices.Add(voice);
            return voice;
        }
    }

    private sealed class RecordedVoice(Entity target, float? startTime, float? rate) : ITimelineAudioVoice
    {
        public Entity Target { get; } = target;
        public float? StartTime { get; } = startTime;
        public float? Rate { get; } = rate;
        public int Pauses { get; private set; }
        public int Resumes { get; private set; }
        public List<float> Stops { get; } = new();

        public void Pause() => Pauses++;

        public void Resume() => Resumes++;

        public void Stop(float fadeSeconds) => Stops.Add(fadeSeconds);
    }
}
