using System.Collections.Concurrent;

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
    IReadOnlyDictionary<string, object?> clipEntry);

/// <summary>
/// Extension hook for user-defined timeline track types. Plugins register a
/// <see cref="TimelineClipBuilder"/> for their custom <c>type</c> name; built-in track
/// names are reserved and always use the canonical v1 clip shape.
/// </summary>
/// <remarks>
/// Spec: the design notes sections 4 and 10. The runtime <see cref="TimelineRegistry"/>
/// handles the orthogonal concern of binder factories; together the two registries let a
/// plugin ship a fully-loaded custom track type (parser + binder) without touching the
/// engine source.
/// </remarks>
internal static class TimelineClipBuilderRegistry
{
    private readonly record struct Registration(
        TimelineClipBuilder Build,
        bool Collectible,
        Action<IReadOnlyDictionary<string, object?>>? ValidateTrack);

    private static readonly ConcurrentDictionary<string, Registration> Builders = new(StringComparer.Ordinal);

    /// <summary>
    /// Register a builder for <paramref name="trackTypeName"/>. A <paramref name="collectible"/>
    /// builder references a collectible assembly and is dropped when play mode exits.
    /// </summary>
    internal static void Register(
        string trackTypeName,
        TimelineClipBuilder builder,
        bool collectible,
        Action<IReadOnlyDictionary<string, object?>>? validateTrack = null)
    {
        ArgumentException.ThrowIfNullOrEmpty(trackTypeName);
        ArgumentNullException.ThrowIfNull(builder);
        Builders[trackTypeName] = new(builder, collectible, validateTrack);
    }

    internal static void ValidateTrack(string trackTypeName, IReadOnlyDictionary<string, object?> entry)
    {
        if (Builders.TryGetValue(trackTypeName, out var registration))
            registration.ValidateTrack?.Invoke(entry);
    }

    /// <summary>Remove the builder for <paramref name="trackTypeName"/>, if any.</summary>
    internal static void Unregister(string trackTypeName) => Builders.TryRemove(trackTypeName, out _);

    /// <summary>True if a builder is currently registered for <paramref name="trackTypeName"/>.</summary>
    internal static bool IsRegistered(string trackTypeName) => Builders.ContainsKey(trackTypeName);

    /// <summary>Look up a registered builder.</summary>
    internal static bool TryGet(string trackTypeName, out TimelineClipBuilder? builder)
    {
        if (Builders.TryGetValue(trackTypeName, out var found))
        {
            builder = found.Build;
            return true;
        }
        builder = null;
        return false;
    }

    /// <summary>Drop the builders that reference a collectible assembly.</summary>
    internal static void ResetForPlayExit()
    {
        foreach (var entry in Builders)
        {
            if (entry.Value.Collectible)
                Builders.TryRemove(entry);
        }
    }

    /// <summary>Test helper: drop every registered builder. Production code should not call this.</summary>
    internal static void ResetForTests() => Builders.Clear();
}
