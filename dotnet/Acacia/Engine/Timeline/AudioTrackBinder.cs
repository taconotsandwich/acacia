namespace Acacia.Engine.Timeline;

/// <summary>
/// Built-in binder for <see cref="TimelineAudioClip"/>. On clip enter, resolves the audio asset
/// through <see cref="Assets.TryGetLoaded{T}"/>, calls <see cref="AudioComponent.SetSound"/>,
/// and starts playback. On clip exit, stops all voices on the component, optionally with the
/// clip's configured fade-out.
/// </summary>
/// <remarks>
/// <para>
/// The binder assumes the audio asset is already loaded (the timeline's asset-pipeline
/// integration is responsible for preloading every referenced clip when the timeline asset
/// loads). If the asset is not yet resident the binder silently skips playback rather than
/// blocking on a synchronous load.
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
        // Audio playback is driven by AudioComponent voices once started; per-frame Evaluate
        // is intentionally a no-op so we do not re-trigger SetSound/Play every tick.
    }

    /// <inheritdoc/>
    public void OnClipEnter(EntityRef entity, TimelineClip clip)
    {
        if (entity.Inner.Bits == 0) return;
        if (clip is not TimelineAudioClip audioClip) return;
        if (audioClip.Sound.IsEmpty) return;

        if (!Assets.TryGetLoaded(audioClip.Sound, out var asset) || asset is null) return;

        var component = new Node(entity.Inner).Get<AudioComponent>();
        if (component is null) return;

        component.SetSound(asset);
        component.Play();
    }

    /// <inheritdoc/>
    public void OnClipExit(EntityRef entity, TimelineClip clip)
    {
        if (entity.Inner.Bits == 0) return;
        if (clip is not TimelineAudioClip audioClip) return;

        var component = new Node(entity.Inner).Get<AudioComponent>();
        if (component is null) return;

        component.StopAll(audioClip.FadeOutSeconds);
    }
}
