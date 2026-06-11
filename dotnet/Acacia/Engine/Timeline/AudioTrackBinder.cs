namespace Acacia.Engine.Timeline;

/// <summary>
/// Built-in binder for <see cref="TimelineAudioClip"/>. On clip enter, resolves the audio asset
/// through <see cref="Assets.TryGetLoaded{T}"/>, calls <see cref="AudioSource3D.SetSound"/>,
/// and starts playback. On clip exit, stops all voices on the component, optionally with the
/// clip's configured fade-out.
/// </summary>
/// <remarks>
/// <para>
/// The binder assumes the audio asset is already loaded (the timeline's asset-pipeline
/// integration is responsible for preloading every referenced clip when the timeline asset
/// loads). Missing assets are treated as authoring/runtime errors instead of being ignored.
/// </para>
/// <para>
/// Spec: the design notes section 4.5. Hand-written rather than generated because the
/// dispatch has no per-track variability.
/// </para>
/// </remarks>
public sealed class AudioTrackBinder : ITrackBinder
{
    /// <inheritdoc/>
    public void Evaluate(EntityRef entity, TimelineClip clip, float localTime, float normalizedTime)
    {
        if (clip is not TimelineAudioClip)
            throw new ArgumentException(
                "AudioTrackBinder requires a TimelineAudioClip.",
                nameof(clip));
        // Audio playback is driven by AudioComponent voices once started; per-frame Evaluate
        // is intentionally a no-op so we do not re-trigger SetSound/Play every tick.
    }

    /// <inheritdoc/>
    public void OnClipEnter(EntityRef entity, TimelineClip clip)
    {
        if (clip is not TimelineAudioClip audioClip)
            throw new ArgumentException(
                "AudioTrackBinder requires a TimelineAudioClip.",
                nameof(clip));
        if (audioClip.Sound.IsEmpty)
            throw new InvalidOperationException("Timeline audio clip requires a sound asset.");
        if (entity.Inner.Bits == 0)
            throw new InvalidOperationException("Timeline audio clip target is empty.");

        if (!Assets.TryGetLoaded(audioClip.Sound, out var asset) || asset is null)
            throw new InvalidOperationException(
                $"Timeline audio clip references an unloaded asset '{audioClip.Sound}'.");

        var component = new Node(entity.Inner).Get<AudioSource3D>();
        if (component is null)
            throw new InvalidOperationException(
                "Timeline audio clip target does not have an AudioSource3D component.");

        component.SetSound(asset);
        component.Play();
    }

    /// <inheritdoc/>
    public void OnClipExit(EntityRef entity, TimelineClip clip)
    {
        if (clip is not TimelineAudioClip audioClip)
            throw new ArgumentException(
                "AudioTrackBinder requires a TimelineAudioClip.",
                nameof(clip));
        if (entity.Inner.Bits == 0)
            throw new InvalidOperationException("Timeline audio clip target is empty.");

        var component = new Node(entity.Inner).Get<AudioSource3D>();
        if (component is null)
            throw new InvalidOperationException(
                "Timeline audio clip target does not have an AudioSource3D component.");

        component.StopAll(audioClip.FadeOutSeconds);
    }
}
