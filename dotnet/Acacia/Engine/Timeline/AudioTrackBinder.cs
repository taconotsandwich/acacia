namespace Acacia.Engine.Timeline;

/// <summary>
/// Built-in binder for audio tracks. Implementation lands alongside <c>TimelineAudioClip</c>;
/// this stub exists so the generated <c>GeneratedTrackBinders.Register</c> call resolves at
/// compile time while the binder body is iterated on.
/// </summary>
/// <remarks>
/// Spec: the design notes section 4.5. Hand-written rather than generated because the
/// body has no per-track variability.
/// </remarks>
public sealed class AudioTrackBinder : ITrackBinder
{
    /// <inheritdoc/>
    public void Evaluate(EntityRef entity, TimelineClip clip, float localTime, float normalizedTime) { }

    /// <inheritdoc/>
    public void OnClipEnter(EntityRef entity, TimelineClip clip)
    {
        // TODO(timeline): implement AudioComponent.SetSound(audioClip.Asset) and Play().
    }

    /// <inheritdoc/>
    public void OnClipExit(EntityRef entity, TimelineClip clip)
    {
        // TODO(timeline): AudioComponent.StopAll().
    }
}
