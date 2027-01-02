using Acacia.Engine.Animation;
using Acacia.Engine.Audio;
using Acacia.Engine.CompilerServices;

namespace Acacia.Engine.Timeline;

/// <summary>
/// Built-in binder for <see cref="TimelineAudioClip"/>. It starts loading every sound on its
/// track through <see cref="Assets.Load{T}"/> when the timeline is assigned and keeps the handles
/// until the player replaces its binders or is destroyed. Each entered clip owns one voice,
/// started on its first evaluation with a loaded sound, at the clip's local time, so a clip
/// entered late in a frame or whose sound finishes loading later still plays in sync. Seeking,
/// pausing, wrapping, muting a track and stopping the player act on that voice alone, so
/// overlapping clips and voices the timeline did not start keep playing.
/// </summary>
/// <remarks>
/// <para>
/// A sound that failed to load or is missing throws when its clip would start instead of being
/// ignored. A clip that exits before its sound loads never starts. A clip with no sound yet, as
/// a new clip has until one is picked, plays nothing.
/// </para>
/// <para>
/// The player exits a clip when the head leaves it and on stop, finish, disable, destroy and a
/// new timeline, which stops the clip's voice with its fade-out. It does not call binders from
/// <c>Pause</c> or <c>Seek</c>. A seek or wrap shows on the next tick as a head the voice did not
/// leave behind. The rest is read by one continuation per voice, once a frame: a pause, a mute,
/// or a head outside the clip.
/// </para>
/// <para>
/// Hand-written rather than generated because the dispatch has no per-track variability.
/// </para>
/// </remarks>
internal sealed partial class AudioTrackBinder
    : ITimelineContextTrackBinder,
        ITrackAssetOwner,
        ITimelineCheckpointBinder
{
    private readonly ITimelineAudioOutput _output;
    private readonly Dictionary<AssetId, AssetHandle<AudioClipAsset>> _sounds = new();

    // Entered clips and their targets. An entered clip with no voice starts on its next
    // evaluation with a loaded sound.
    private readonly Dictionary<TimelineAudioClip, Entity> _entered = new();
    private readonly Dictionary<TimelineAudioClip, ClipVoice> _voices = new();

    /// <summary>Create a binder that plays through the target's <see cref="AudioSource3D"/>.</summary>
    public AudioTrackBinder()
        : this(SourceOutput.Instance) { }

    // Engine tests have no live world, so they replace the AudioSource3D output.
    internal AudioTrackBinder(ITimelineAudioOutput output) => _output = output;

    /// <inheritdoc/>
    public void Evaluate(Entity entity, TimelineClip clip, float localTime, float normalizedTime) =>
        RequireAudioClip(clip);

    /// <inheritdoc/>
    public void Evaluate(TimelineEvaluationContext context, TimelineClip clip, float localTime, float normalizedTime)
    {
        // A clip whose enter threw, including one of another kind, has nothing to play.
        if (clip is not TimelineAudioClip audioClip || !_entered.TryGetValue(audioClip, out var target))
            return;
        var player = context.Player;
        // Replay is silent; the next normal playing tick resynchronizes the entered clips.
        if (player.IsReplaying || player.State != TimelinePlaybackState.Playing)
            return;

        float head = player.CurrentTime;
        float time = context.TimelineTime;
        _voices.TryGetValue(audioClip, out var voice);
        // A voice the head did not leave here missed a seek or a wrap.
        if (voice is not null && (voice.Head != head || time < head))
        {
            Drop(audioClip, voice, 0f);
            voice = null;
        }

        // Audio has no reverse, so a head running backwards is silent until it runs forward.
        if (player.LoopMode != LoopMode.Loop && time < head)
        {
            if (voice is not null)
                Drop(audioClip, voice, 0f);
            return;
        }

        // A head that did not move is a player at speed zero: the sound waits with it.
        bool held = time == head;
        float rate = audioClip.SpeedMultiplier * player.Speed;
        if (voice is not null && !held && voice.Rate != rate)
        {
            Drop(audioClip, voice, 0f);
            voice = null;
        }

        voice ??= Start(context, audioClip, target, localTime, rate);
        if (voice is null)
            return;
        if (held)
            voice.Hold();
        else
            voice.Release();
        voice.Head = time;
    }

    /// <inheritdoc/>
    public void OnClipEnter(TimelineEvaluationContext context, TimelineClip clip)
    {
        var audioClip = RequireAudioClip(clip);
        // Not entered, so it has nothing to start or to stop.
        if (audioClip.Sound.IsEmpty)
            return;
        var target = ResolveTarget(context);
        if (target.Bits == 0)
            throw new InvalidOperationException("Timeline audio clip target is empty.");

        LoadSound(audioClip.Sound);
        // The player evaluates the entered clip later in the same tick, which starts it.
        _entered[audioClip] = target;
    }

    /// <inheritdoc/>
    public void OnClipExit(TimelineEvaluationContext context, TimelineClip clip)
    {
        var audioClip = RequireAudioClip(clip);
        _entered.Remove(audioClip);
        if (_voices.TryGetValue(audioClip, out var voice))
            Drop(audioClip, voice, FadeOf(audioClip));
    }

    void ITrackAssetOwner.LoadAssets(TimelineTrack track)
    {
        foreach (var clip in track.Clips)
        {
            if (clip is TimelineAudioClip { Sound.IsEmpty: false } audioClip)
                LoadSound(audioClip.Sound);
        }
    }

    void ITrackAssetOwner.ReleaseAssets()
    {
        var failures = new CallbackFailures();
        try
        {
            StopVoices();
        }
        catch (Exception exception)
        {
            failures.Add(exception);
        }
        foreach (var sound in _sounds.Values)
        {
            try
            {
                sound.Dispose();
            }
            catch (Exception exception)
            {
                failures.Add(exception);
            }
        }
        _sounds.Clear();
        _entered.Clear();
        failures.ThrowIfAny();
    }

    private ClipVoice? Start(
        TimelineEvaluationContext context,
        TimelineAudioClip clip,
        Entity target,
        float localTime,
        float rate
    )
    {
        var sound = LoadSound(clip.Sound);
        if (sound.HasFailed)
        {
            // Thrown once: the clip waits to be entered again.
            _entered.Remove(clip);
            throw new InvalidOperationException(
                $"Timeline audio clip '{clip.Id}' could not load sound '{clip.Sound}' ({sound.State}): "
                    + (sound.Error ?? "no error was reported")
            );
        }
        if (!sound.IsLoaded)
            return null;

        float? played = rate is 1f or <= 0f ? null : rate;
        var voice = new ClipVoice(
            _output.Start(target, sound.Asset, localTime, played),
            context.Player,
            context.Track,
            rate
        );
        _voices[clip] = voice;

        // The watcher outlives the script that happened to be running, so it takes no scope.
        using (ScriptContinuationScope.Enter(default))
            ContinuationScheduler.Add(new PendingContinuation(() => Reconcile(clip, voice)));
        return voice;
    }

    private bool Reconcile(TimelineAudioClip clip, ClipVoice voice)
    {
        if (!_voices.TryGetValue(clip, out var current) || !ReferenceEquals(current, voice))
            return true;

        var player = voice.Player;
        if (voice.Track.Muted || player.CurrentTime < clip.StartTime || player.CurrentTime >= clip.EndTime)
        {
            Drop(clip, voice, FadeOf(clip));
            return true;
        }

        if (player.State == TimelinePlaybackState.Paused)
            voice.Hold();
        return false;
    }

    private void Drop(TimelineAudioClip clip, ClipVoice voice, float fadeSeconds)
    {
        _voices.Remove(clip);
        voice.Stop(fadeSeconds);
    }

    private void StopVoices()
    {
        var voices = _voices.Values.ToArray();
        _voices.Clear();
        var failures = new CallbackFailures();
        foreach (var voice in voices)
        {
            try
            {
                voice.Stop(0f);
            }
            catch (Exception exception)
            {
                failures.Add(exception);
            }
        }
        failures.ThrowIfAny();
    }

    private AssetHandle<AudioClipAsset> LoadSound(AssetRef<AudioClipAsset> sound)
    {
        if (!_sounds.TryGetValue(sound.Id, out var handle))
        {
            handle = Assets.Load(sound);
            _sounds.Add(sound.Id, handle);
        }
        return handle;
    }

    private static Entity ResolveTarget(TimelineEvaluationContext context) =>
        context.Bindings.TryGetEntity(context.Track.BindingId, out var entity)
            ? entity
            : throw new InvalidOperationException("Timeline audio target is missing.");

    // The loader does not bound fade_out, and a refused fade would throw out of the scheduler.
    private static float FadeOf(TimelineAudioClip clip) =>
        clip.FadeOutSeconds is > 0f and < float.PositiveInfinity ? clip.FadeOutSeconds : 0f;

    private static TimelineAudioClip RequireAudioClip(TimelineClip clip) =>
        clip as TimelineAudioClip
        ?? throw new ArgumentException("AudioTrackBinder requires a TimelineAudioClip.", nameof(clip));

    private sealed class ClipVoice(ITimelineAudioVoice voice, TimelinePlayer player, TimelineTrack track, float rate)
    {
        private bool _held;

        public TimelinePlayer Player { get; } = player;
        public TimelineTrack Track { get; } = track;
        public float Rate { get; } = rate;

        /// <summary>Where the head stood after this voice's last evaluation.</summary>
        public float Head { get; set; }

        public void Hold()
        {
            if (_held)
                return;
            _held = true;
            voice.Pause();
        }

        public void Release()
        {
            if (!_held)
                return;
            _held = false;
            voice.Resume();
        }

        public void Stop(float fadeSeconds) => voice.Stop(fadeSeconds);
    }

    private sealed class SourceOutput : ITimelineAudioOutput
    {
        public static readonly SourceOutput Instance = new();

        public void Validate(Entity target) => _ = RequireSource(target);

        public ITimelineAudioVoice Start(Entity target, AudioClipAsset sound, float startTime, float? rate)
        {
            var source = RequireSource(target);
            source.SetSound(sound);
            AudioPlayOptions options = source.PlayOptions with { StartTime = startTime };
            if (rate is { } played)
                options = options with { PlaybackRate = played };
            return new SourceVoice(source.Play(options));
        }

        private static AudioSource3D RequireSource(Entity target) =>
            new Node(target).Get<AudioSource3D>()
            ?? throw new InvalidOperationException(
                "Timeline audio clip target does not have an AudioSource3D component."
            );
    }

    // A voice that ran out of sound or lost its source is not an error to the clip that owned it.
    private sealed class SourceVoice(AudioVoice voice) : ITimelineAudioVoice
    {
        public void Pause()
        {
            if (!voice.IsValid)
                return;
            try
            {
                voice.Pause();
            }
            catch (InvalidOperationException) when (!voice.IsValid) { } // Voice completed between state and pause.
        }

        public void Resume()
        {
            if (!voice.IsValid)
                return;
            try
            {
                voice.Resume();
            }
            catch (InvalidOperationException) when (!voice.IsValid) { } // Voice completed between state and resume.
        }

        public void Stop(float fadeSeconds)
        {
            if (!voice.IsValid)
                return;
            try
            {
                voice.Stop(fadeSeconds);
            }
            catch (InvalidOperationException) when (!voice.IsValid) { } // Voice completed between state and stop.
        }
    }

    /// <summary>
    /// Capture logical clip residency, not device cursors or voice handles. Restore
    /// stops this binder's voices and queues entered clips for the next normal tick.
    /// </summary>
    public ITimelineTrackCheckpoint CaptureCheckpoint(TimelineEvaluationContext context)
    {
        var target = ResolveTarget(context);
        _output.Validate(target);
        foreach (var sound in _sounds.Values)
            if (sound.HasFailed)
                throw new InvalidOperationException("Cannot checkpoint failed timeline audio.");
        return new Checkpoint(this, target, new(_entered), new(_sounds));
    }

    private sealed class Checkpoint(
        AudioTrackBinder binder,
        Entity target,
        Dictionary<TimelineAudioClip, Entity> entered,
        Dictionary<AssetId, AssetHandle<AudioClipAsset>> sounds
    ) : ITimelineTrackCheckpoint
    {
        public void Validate(TimelineEvaluationContext context)
        {
            binder._output.Validate(target);
            foreach (var (id, sound) in sounds)
                if (
                    !binder._sounds.TryGetValue(id, out var current)
                    || !ReferenceEquals(current, sound)
                    || current.HasFailed
                )
                    throw new InvalidOperationException("Timeline audio residency changed since capture.");
        }

        public void Restore(TimelineEvaluationContext context)
        {
            binder.StopVoices();
            binder._entered.Clear();
            // An entered clip with no voice starts on its next normal playing evaluation.
            foreach (var (clip, entity) in entered)
                binder._entered.Add(clip, entity);
        }
    }
}
