using System.Collections.Concurrent;

namespace Acacia.Engine.Timeline;

/// <summary>
/// Extension hook for user-defined timeline track types. Plugins register a
/// <see cref="TimelineClipBuilder"/> for their custom <c>type</c> name; built-in track
/// names are reserved and always use the canonical clip shape.
/// </summary>
/// <remarks>
/// The runtime <see cref="TimelineRegistry"/> handles the orthogonal concern of binder
/// factories; together the two registries let a plugin ship a fully-loaded custom track type
/// (parser + binder) without touching the engine source.
/// </remarks>
internal static class TimelineClipBuilderRegistry
{
    private readonly record struct Registration(
        TimelineClipBuilder Build,
        bool Collectible,
        Action<IReadOnlyDictionary<string, object?>>? ValidateTrack
    );

    private static readonly ConcurrentDictionary<string, Registration> Builders = new(StringComparer.Ordinal);

    /// <summary>
    /// Register a builder for <paramref name="trackTypeName"/>. A <paramref name="collectible"/>
    /// builder references a collectible assembly and is dropped when play mode exits.
    /// </summary>
    internal static void Register(
        string trackTypeName,
        TimelineClipBuilder builder,
        bool collectible,
        Action<IReadOnlyDictionary<string, object?>>? validateTrack = null
    )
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
