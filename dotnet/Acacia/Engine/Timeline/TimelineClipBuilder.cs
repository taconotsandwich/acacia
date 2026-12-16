namespace Acacia.Engine.Timeline;

/// <summary>
/// Delegate that constructs a <see cref="TimelineClip"/> (or a subclass) from the
/// deserialized TOML view of a single clip entry. Called by <see cref="TimelineTomlLoader"/>
/// when the track's <c>type</c> name is registered here.
/// </summary>
/// <param name="id">Stable authored clip id, already parsed from the TOML.</param>
/// <param name="startTime">Clip start time in seconds, already parsed from the TOML.</param>
/// <param name="duration">Clip duration in seconds.</param>
/// <param name="trackEntry">The parent track's dictionary (for fields shared at the track level).</param>
/// <param name="clipEntry">The clip's own dictionary (for fields like <c>keyframes</c>).</param>
/// <returns>
/// A constructed clip. Returning a typed subclass (e.g. <see cref="TimelineCurveClip{T}"/>)
/// is what lets <see cref="TimelinePlayer"/>'s value-track dispatch sample the clip and feed
/// the blend coordinator; returning a bare <see cref="TimelineClip"/> drops the track on the
/// non-blending path.
/// </returns>
internal delegate TimelineClip TimelineClipBuilder(
    TimelineClipId id,
    float startTime,
    float duration,
    IReadOnlyDictionary<string, object?> trackEntry,
    IReadOnlyDictionary<string, object?> clipEntry
);
