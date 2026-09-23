namespace Acacia.Engine.Timeline;

/// <summary>
/// Built-in binder for <see cref="TimelineAudioClip"/>. It starts loading every sound on its
/// track through <see cref="Assets.Load{T}"/> when the timeline is assigned and keeps the handles
/// until the player replaces its binders or is destroyed. An entered clip starts on its first
/// evaluation with a loaded sound, at the clip's local time, so a clip entered late in a frame or
/// whose sound finishes loading later still plays in sync. On clip exit, it stops all voices on
/// the target's <see cref="AudioSource3D"/> with the clip's fade-out.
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
public sealed class AudioTrackBinder : ITrackBinder, ITrackAssetOwner
{
    private readonly Dictionary<AssetId, AssetHandle<AudioClipAsset>> _sounds = new();
    private readonly HashSet<TimelineAudioClip> _pendingStarts = new();
    private readonly Action<EntityRef, AudioClipAsset, float> _play;
    private readonly Action<EntityRef, float> _stopAll;

    /// <summary>Create a binder that plays through the target's <see cref="AudioSource3D"/>.</summary>
    public AudioTrackBinder() : this(PlayOnSource, StopAllOnSource) { }

    // Engine tests have no live world, so they replace the two AudioSource3D calls.
    internal AudioTrackBinder(Action<EntityRef, AudioClipAsset, float> play, Action<EntityRef, float> stopAll)
    {
        _play = play;
        _stopAll = stopAll;
    }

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

        _pendingStarts.Remove(audioClip);
        _play(entity, sound.Asset, localTime);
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
        // The player evaluates the entered clip later in the same tick, which starts it.
        _pendingStarts.Add(audioClip);
    }

    /// <inheritdoc/>
    public void OnClipExit(EntityRef entity, TimelineClip clip)
    {
        var audioClip = RequireAudioClip(clip);
        _pendingStarts.Remove(audioClip);
        if (entity.Inner.Bits == 0)
            throw new InvalidOperationException("Timeline audio clip target is empty.");

        _stopAll(entity, audioClip.FadeOutSeconds);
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
        foreach (var sound in _sounds.Values)
            sound.Dispose();
        _sounds.Clear();
        _pendingStarts.Clear();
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

    private static void PlayOnSource(EntityRef entity, AudioClipAsset sound, float startTime)
    {
        var source = RequireSource(entity);
        source.SetSound(sound);
        source.Play(new AudioPlayOptions { StartTime = startTime });
    }

    private static void StopAllOnSource(EntityRef entity, float fadeSeconds) =>
        RequireSource(entity).StopAll(fadeSeconds);

    private static AudioSource3D RequireSource(EntityRef entity) =>
        new Node(entity.Inner).Get<AudioSource3D>()
        ?? throw new InvalidOperationException(
            "Timeline audio clip target does not have an AudioSource3D component.");
}
