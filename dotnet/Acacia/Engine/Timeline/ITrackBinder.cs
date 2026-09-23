using System.Diagnostics.CodeAnalysis;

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
    /// Called once per frame when the track has an active clip, or a curve clip that fills the
    /// current time through its <see cref="ClipExtrapolation"/>. The clip is passed so
    /// typed binders can cast to their concrete subtype (e.g. <see cref="TimelineCurveClip{T}"/>)
    /// and sample their own payload without the player having to know the value type.
    /// </summary>
    /// <param name="entity">The entity owning the <c>TimelinePlayer</c>'s resolved target.</param>
    /// <param name="clip">The active or extrapolating clip.</param>
    /// <param name="localTime">
    /// Time in seconds relative to the clip's start, scaled by speed, and mapped by the clip's
    /// extrapolation outside its range.
    /// </param>
    /// <param name="normalizedTime">
    /// Progress through the clip in <c>[0, 1]</c>, mapped the same way outside its range.
    /// </param>
    void Evaluate(EntityRef entity, TimelineClip clip, float localTime, float normalizedTime);

    /// <summary>
    /// Called when the playback head enters <paramref name="clip"/>, by playing into it or by
    /// jumping into it (play, seek, a loop wrap, a new timeline). Exactly one
    /// <see cref="OnClipExit"/> follows. A zero-duration clip gets no exit: it is called when
    /// the head plays forward across its time.
    /// </summary>
    void OnClipEnter(EntityRef entity, TimelineClip clip) { }

    /// <summary>
    /// Called once for every <see cref="OnClipEnter"/> of a clip with a duration: when the
    /// playback head leaves <paramref name="clip"/>, or when the player stops, finishes, is
    /// disabled or destroyed, or replaces its timeline.
    /// </summary>
    void OnClipExit(EntityRef entity, TimelineClip clip) { }

    /// <summary>Return an authoring diagnostic for an incompatible clip, or null when valid.</summary>
    string? ValidateClip(TimelineClip clip) => null;

    /// <summary>
    /// Stable identifier for the target property this binder writes to. The blend coordinator
    /// pools values by <c>(entity, PropertyPath)</c>, so two binders that share a property
    /// path participate in the same weighted blend. The default implementation returns the
    /// implementing type's name, which is unique enough to prevent accidental cross-blend
    /// between unrelated binders. Built-in Transform binders override this to return the
    /// concrete property path (e.g. <c>"Transform3D.LocalPosition"</c>) so user-defined
    /// binders targeting the same property can opt into the blend pool by returning the
    /// same string.
    /// </summary>
    string PropertyPath => GetType().Name;
}

/// <summary>
/// Typed binder for value tracks. The concrete binder is generated; the convention is that
/// <c>Evaluate</c> samples the clip's curve and forwards to <see cref="Apply"/> with
/// the resolved value, so component-property writers only have to implement <c>Apply</c>.
/// </summary>
/// <typeparam name="T">Value type of the sampled curve.</typeparam>
public interface ITrackBinder<T> : ITrackBinder
{
    /// <summary>Apply a sampled value to the target component field.</summary>
    void Apply(EntityRef entity, T value);

    /// <summary>
    /// Read the target's current value, so the timeline can restore it once no player drives the
    /// property. Return false, without throwing, when the entity is dead or lacks the component. A
    /// binder that keeps this default is never restored: the property keeps its last timeline value.
    /// </summary>
    bool TryRead(EntityRef entity, [MaybeNullWhen(false)] out T value)
    {
        value = default;
        return false;
    }
}

/// <summary>
/// A track binder that holds assets for its track: <see cref="TimelinePlayer.SetTimeline"/>
/// starts loading them when it creates the binder, and the player releases them when it
/// replaces the binder or is destroyed.
/// </summary>
internal interface ITrackAssetOwner
{
    /// <summary>Start loading every asset <paramref name="track"/> references.</summary>
    void LoadAssets(TimelineTrack track);

    /// <summary>Release every asset this binder holds.</summary>
    void ReleaseAssets();
}
