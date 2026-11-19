namespace Acacia.Engine.Timeline;

/// <summary>
/// Built-in binder for <see cref="TimelineAudioClip"/>. It starts loading every sound on its
/// track through <see cref="Assets.Load{T}"/> when the timeline is assigned and keeps the handles
/// until the player replaces its binders or is destroyed. An entered clip starts on its first
/// evaluation with a loaded sound, at the clip's local time, so a clip entered late in a frame or
/// whose sound finishes loading later still plays in sync. On clip exit, it stops only the
/// voice it started, with the clip's fade-out.
/// </summary>
/// <remarks>
/// <para>
/// A sound that failed to load or is missing throws when its clip would start instead of being
/// ignored. A clip that exits before its sound loads never starts.
/// </para>
/// <para>
/// Spec: the design notes section 4.5. Hand-written rather than generated because the
/// dispatch has no per-track variability.
/// </para>
/// </remarks>
public sealed partial class AudioTrackBinder : ITimelineContextTrackBinder, ITrackAssetOwner, ITimelineCheckpointBinder
{
    private readonly Dictionary<AssetId, AssetHandle<AudioClipAsset>> _sounds = new();
    private readonly HashSet<TimelineAudioClip> _pendingStarts = new();
    private readonly Dictionary<TimelineAudioClip, EntityRef> _active = new();
    private readonly Dictionary<TimelineAudioClip, AudioVoice> _voices = new();
    private readonly Func<EntityRef, AudioClipAsset, float, AudioVoice> _play;
    private readonly Action<AudioVoice, float> _stop;
    private readonly Action<EntityRef> _validateSource;

    /// <summary>Create a binder that plays through the target's <see cref="AudioSource3D"/>.</summary>
    public AudioTrackBinder() : this(PlayOnSource, StopVoice, entity => _ = RequireSource(entity)) { }

    // Engine tests have no live world, so they replace the two AudioSource3D calls.
    internal AudioTrackBinder(Func<EntityRef, AudioClipAsset, float, AudioVoice> play,
        Action<AudioVoice, float> stop, Action<EntityRef> validateSource)
    {
        _play = play;
        _stop = stop;
        _validateSource = validateSource;
    }

    void ITimelineContextTrackBinder.Evaluate(TimelineEvaluationContext context, TimelineClip clip, float localTime, float normalizedTime)
    {
        if (context.Player.IsReplaying || context.Player.State != PlaybackState.Playing) return;
        Evaluate(ResolveTarget(context), clip, localTime, normalizedTime);
    }

    void ITimelineContextTrackBinder.OnClipEnter(TimelineEvaluationContext context, TimelineClip clip) => OnClipEnter(ResolveTarget(context), clip);
    void ITimelineContextTrackBinder.OnClipExit(TimelineEvaluationContext context, TimelineClip clip) => OnClipExit(ResolveTarget(context), clip);

    private static EntityRef ResolveTarget(TimelineEvaluationContext context) =>
        context.Bindings.TryGetEntity(context.Track.BindingId, out var entity)
            ? entity : throw new InvalidOperationException("Timeline audio target is missing.");

    /// <inheritdoc/>
    public void Evaluate(EntityRef entity, TimelineClip clip, float localTime, float normalizedTime)
    {
        var audioClip = RequireAudioClip(clip);
        if (!_pendingStarts.Contains(audioClip)) return;

        var sound = LoadSound(audioClip.Sound);
        if (sound.HasFailed)
        {
            _pendingStarts.Remove(audioClip);
            throw new InvalidOperationException(
                $"Timeline audio clip '{audioClip.Id}' could not load sound '{audioClip.Sound}' ({sound.State}): "
                + (sound.Error ?? "no error was reported"));
        }
        if (!sound.IsLoaded) return;

        _voices[audioClip] = _play(entity, sound.Asset, localTime);
        _pendingStarts.Remove(audioClip);
    }

    /// <inheritdoc/>
    public void OnClipEnter(EntityRef entity, TimelineClip clip)
    {
        var audioClip = RequireAudioClip(clip);
        if (audioClip.Sound.IsEmpty)
            throw new InvalidOperationException("Timeline audio clip requires a sound asset.");
        if (entity.Inner.Bits == 0)
            throw new InvalidOperationException("Timeline audio clip target is empty.");

        LoadSound(audioClip.Sound);
        _active[audioClip] = entity;
        // The player evaluates the entered clip later in the same tick, which starts it.
        _pendingStarts.Add(audioClip);
    }

    /// <inheritdoc/>
    public void OnClipExit(EntityRef entity, TimelineClip clip)
    {
        var audioClip = RequireAudioClip(clip);
        _pendingStarts.Remove(audioClip);
        _active.Remove(audioClip);
        if (entity.Inner.Bits == 0)
            throw new InvalidOperationException("Timeline audio clip target is empty.");

        if (_voices.Remove(audioClip, out var voice)) _stop(voice, audioClip.FadeOutSeconds);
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
        try { StopVoices(); }
        catch (Exception exception) { failures.Add(exception); }
        foreach (var sound in _sounds.Values)
        {
            try { sound.Dispose(); }
            catch (Exception exception) { failures.Add(exception); }
        }
        _sounds.Clear();
        _pendingStarts.Clear();
        _active.Clear();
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

    private static TimelineAudioClip RequireAudioClip(TimelineClip clip) =>
        clip as TimelineAudioClip
        ?? throw new ArgumentException("AudioTrackBinder requires a TimelineAudioClip.", nameof(clip));

    private static AudioVoice PlayOnSource(EntityRef entity, AudioClipAsset sound, float startTime)
    {
        var source = RequireSource(entity);
        source.SetSound(sound);
        return source.Play(new AudioPlayOptions { StartTime = startTime });
    }

    private static void StopVoice(AudioVoice voice, float fadeSeconds)
    {
        if (!voice.IsValid) return;
        try { voice.Stop(fadeSeconds); }
        catch (InvalidOperationException) when (!voice.IsValid) { } // Voice completed between state and stop.
    }

    private void StopVoices()
    {
        var voices = _voices.Values.ToArray();
        _voices.Clear();
        var failures = new CallbackFailures();
        foreach (var voice in voices)
        {
            try { _stop(voice, 0); }
            catch (Exception exception) { failures.Add(exception); }
        }
        failures.ThrowIfAny();
    }

    private static AudioSource3D RequireSource(EntityRef entity) =>
        new Node(entity.Inner).Get<AudioSource3D>()
        ?? throw new InvalidOperationException(
            "Timeline audio clip target does not have an AudioSource3D component.");
}
