namespace Acacia.Engine.Timeline;

/// <summary>
/// Writes a track's sampled value (or fires its event) onto the target entity each frame.
/// Concrete implementations are produced at build time by <c>acacia-bindgen</c> from
/// <c>timeline.toml</c>; user-defined custom track types implement this interface directly and
/// register through the timeline registry.
/// </summary>
/// <remarks>
/// Spec: the design notes section 4.6.
/// </remarks>
public interface ITrackBinder
{
    /// <summary>
    /// Called once per frame when the track has an active clip.
    /// </summary>
    /// <param name="entity">The entity owning the <c>TimelinePlayer</c>'s resolved target.</param>
    /// <param name="localTime">Time in seconds relative to the active clip's start.</param>
    /// <param name="normalizedTime">
    /// <paramref name="localTime"/> divided by the clip's duration, clamped to <c>[0, 1]</c>.
    /// </param>
    void Evaluate(EntityRef entity, float localTime, float normalizedTime);

    /// <summary>
    /// Called on the first frame the playback head enters a clip
    /// (<c>t &gt;= clip.StartTime</c>).
    /// </summary>
    void OnClipEnter(EntityRef entity) { }

    /// <summary>
    /// Called on the first frame the playback head exits a clip
    /// (<c>t &gt;= clip.StartTime + clip.Duration</c>).
    /// </summary>
    void OnClipExit(EntityRef entity) { }
}

/// <summary>
/// Typed binder for value tracks. Sampling produces a <typeparamref name="T"/> which the
/// concrete binder writes to a component field.
/// </summary>
/// <typeparam name="T">Value type of the sampled curve.</typeparam>
public interface ITrackBinder<T> : ITrackBinder
{
    /// <summary>
    /// Apply a sampled value to the target component field. Called by the sampler once the
    /// blend weight for the clip has been resolved.
    /// </summary>
    void Apply(EntityRef entity, T value);
}
