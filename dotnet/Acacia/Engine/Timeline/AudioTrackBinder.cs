namespace Acacia.Engine.Timeline;

/// <summary>
/// Built-in binder for <see cref="TimelineAudioClip"/>. Each clip a player is inside owns one
/// voice, started at the clip's local time. Seeking, pausing, wrapping, muting a track and
/// stopping the player act on that voice alone, so overlapping clips and voices the timeline
/// did not start keep playing.
/// </summary>
/// <remarks>
/// <para>
/// Nothing preloads a timeline's sounds, so whoever owns the timeline keeps them loaded. A sound
/// that is not loaded when its clip starts is an error instead of being ignored.
/// </para>
/// <para>
/// A binder is shared by every player of a timeline asset, and the player does not call binders
/// from <c>Pause</c>, <c>Stop</c> or <c>Seek</c>. A seek or wrap shows on the next tick as a head
/// the voice did not leave behind. The rest is read by one continuation per voice, once a frame:
/// a pause, a stop, a mute, a head outside the clip, or a player that went away.
/// </para>
/// <para>
/// Spec: the design notes section 4.5. Hand-written rather than generated because the
/// dispatch has no per-track variability.
/// </para>
/// </remarks>
public sealed class AudioTrackBinder : ITimelineContextTrackBinder
{
    private readonly ITimelineAudioOutput _output;
    private readonly Dictionary<(TimelinePlayer Player, TimelineAudioClip Clip), ClipVoice> _voices = new();

    /// <summary>Create a binder that plays through each target's <see cref="AudioSource3D"/>.</summary>
    public AudioTrackBinder() : this(SourceOutput.Instance) { }

    internal AudioTrackBinder(ITimelineAudioOutput output) => _output = output;

    /// <inheritdoc/>
    public void Evaluate(EntityRef entity, TimelineClip clip, float localTime, float normalizedTime) =>
        RequireAudioClip(clip);

    /// <inheritdoc/>
    public void Evaluate(
        TimelineEvaluationContext context,
        TimelineClip clip,
        float localTime,
        float normalizedTime)
    {
        var audioClip = RequireAudioClip(clip);
        var player = context.Player;
        var key = (player, audioClip);
        float head = player.CurrentTime;
        float time = context.TimelineTime;

        _voices.TryGetValue(key, out var voice);
        if (voice is not null)
        {
            bool jumped = !voice.Entered && (voice.Head != head || time < head);
            voice.Entered = false;
            if (jumped)
            {
                Drop(key, voice, 0f);
                voice = null;
            }
        }

        // Audio has no reverse, so a head running backwards is silent until it runs forward.
        if (player.Speed < 0f || (player.WrapMode != WrapMode.Loop && time < head))
        {
            if (voice is not null)
                Drop(key, voice, 0f);
            return;
        }

        // A head that did not move is a player at speed zero: the sound waits with it.
        if (time == head)
        {
            voice?.Hold();
            return;
        }

        float rate = audioClip.SpeedMultiplier * MathF.Abs(player.Speed);
        if (voice is not null && voice.Rate != rate)
        {
            Drop(key, voice, 0f);
            voice = null;
        }

        if (voice is null)
            voice = Start(context, key, localTime, rate);
        else
            voice.Release();
        voice.Head = time;
    }

    /// <inheritdoc/>
    public void OnClipEnter(TimelineEvaluationContext context, TimelineClip clip)
    {
        var audioClip = RequireAudioClip(clip);
        var key = (context.Player, audioClip);
        if (_voices.TryGetValue(key, out var previous))
            Drop(key, previous, 0f);

        float local = Math.Max(0f, (context.TimelineTime - clip.StartTime) * clip.SpeedMultiplier);
        var voice = Start(context, key, local, audioClip.SpeedMultiplier * MathF.Abs(context.Player.Speed));
        voice.Entered = true;
    }

    /// <inheritdoc/>
    public void OnClipExit(TimelineEvaluationContext context, TimelineClip clip)
    {
        var audioClip = RequireAudioClip(clip);
        var key = (context.Player, audioClip);
        if (_voices.TryGetValue(key, out var voice))
            Drop(key, voice, FadeOf(audioClip));
    }

    private ClipVoice Start(
        TimelineEvaluationContext context,
        (TimelinePlayer Player, TimelineAudioClip Clip) key,
        float localTime,
        float rate)
    {
        if (key.Clip.Sound.IsEmpty)
            throw new InvalidOperationException("Timeline audio clip requires a sound asset.");
        if (!context.Bindings.TryGetEntity(context.Track.BindingId, out var entity) || entity.Inner.Bits == 0)
            throw new InvalidOperationException("Timeline audio clip target is empty.");

        var options = new AudioPlayOptions
        {
            StartTime = localTime,
            PlaybackRate = rate is 1f or <= 0f ? null : rate,
        };
        var voice = new ClipVoice(
            _output.Start(entity, key.Clip.Sound, options),
            key.Player.Entity,
            context.Asset,
            context.Track,
            rate);
        _voices[key] = voice;

        // The watcher outlives the script that happened to be running, so it takes no scope.
        using (ScriptContinuationScope.Enter(default))
            ContinuationScheduler.Add(new PendingContinuation(() => Reconcile(key, voice)));
        return voice;
    }

    private bool Reconcile((TimelinePlayer Player, TimelineAudioClip Clip) key, ClipVoice voice)
    {
        if (!_voices.TryGetValue(key, out var current) || !ReferenceEquals(current, voice))
            return true;

        var (player, clip) = key;
        // Releasing a script clears its entity, so a destroyed player only shows against the one it had.
        bool gone = player.Entity.Inner.Bits != voice.Owner.Inner.Bits
            || (voice.Owner.Inner.Bits != 0 && !voice.Owner.IsAlive);
        bool over = gone
            || player.State == PlaybackState.Stopped
            || player.Timeline != voice.Asset
            || voice.Track.Muted
            || player.CurrentTime < clip.StartTime
            || player.CurrentTime >= clip.EndTime;
        if (over)
        {
            Drop(key, voice, FadeOf(clip));
            return true;
        }

        if (player.State == PlaybackState.Paused)
            voice.Hold();
        return false;
    }

    private void Drop((TimelinePlayer Player, TimelineAudioClip Clip) key, ClipVoice voice, float fadeSeconds)
    {
        _voices.Remove(key);
        voice.Stop(fadeSeconds);
    }

    // The loader does not bound fade_out, and a refused fade would throw out of the scheduler.
    private static float FadeOf(TimelineAudioClip clip) =>
        clip.FadeOutSeconds is > 0f and < float.PositiveInfinity ? clip.FadeOutSeconds : 0f;

    private static TimelineAudioClip RequireAudioClip(TimelineClip clip) =>
        clip as TimelineAudioClip
        ?? throw new ArgumentException("AudioTrackBinder requires a TimelineAudioClip.", nameof(clip));

    private sealed class ClipVoice(
        ITimelineAudioVoice voice,
        EntityRef owner,
        TimelineAsset asset,
        TimelineTrack track,
        float rate)
    {
        private bool _held;

        /// <summary>The entity the player was on when this voice started.</summary>
        public EntityRef Owner { get; } = owner;

        public TimelineAsset Asset { get; } = asset;
        public TimelineTrack Track { get; } = track;
        public float Rate { get; } = rate;

        /// <summary>Where the head stood after this voice's last evaluation.</summary>
        public float Head { get; set; }

        /// <summary>Started by a crossing this tick, which the tick's own evaluation must not read as a jump.</summary>
        public bool Entered { get; set; }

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

        public ITimelineAudioVoice Start(EntityRef target, AssetRef<AudioClipAsset> sound, in AudioPlayOptions options)
        {
            // TryGetLoaded only knows data assets; an audio clip comes through the asset server.
            // The source keeps its own hold on the sound, so this one ends with the method.
            using var handle = Assets.Load(sound);
            if (!handle.IsLoaded)
                throw new InvalidOperationException(
                    $"Timeline audio clip references an unloaded asset '{sound}'.");

            var component = new Node(target.Inner).Get<AudioSource3D>();
            if (component is null)
                throw new InvalidOperationException(
                    "Timeline audio clip target does not have an AudioSource3D component.");

            component.SetSound(handle.Asset);
            return new SourceVoice(component.Play(options));
        }
    }

    // A voice that ran out of sound or lost its source is not an error to the clip that owned it.
    private sealed class SourceVoice(AudioVoice voice) : ITimelineAudioVoice
    {
        public void Pause()
        {
            if (voice.IsValid)
                voice.Pause();
        }

        public void Resume()
        {
            if (voice.IsValid)
                voice.Resume();
        }

        public void Stop(float fadeSeconds)
        {
            if (voice.IsValid)
                voice.Stop(fadeSeconds);
        }
    }
}

/// <summary>Where <see cref="AudioTrackBinder"/> starts a clip's voice.</summary>
internal interface ITimelineAudioOutput
{
    ITimelineAudioVoice Start(EntityRef target, AssetRef<AudioClipAsset> sound, in AudioPlayOptions options);
}

/// <summary>The one voice a playing timeline audio clip owns.</summary>
internal interface ITimelineAudioVoice
{
    void Pause();
    void Resume();
    void Stop(float fadeSeconds);
}
