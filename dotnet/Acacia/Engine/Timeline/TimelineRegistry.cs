using System.Collections.Concurrent;
using System.ComponentModel;
using System.Runtime.CompilerServices;
using Acacia.Engine.CompilerServices;

namespace Acacia.Engine.Timeline;

/// <summary>
/// Process-wide registry mapping <see cref="TrackTypeId"/>s to <see cref="ITrackBinder"/>
/// factories. The generated <c>GeneratedTrackBinders.Register</c> entry point populates the
/// built-in track types at startup, a class marked <see cref="AnimationPropertyAttribute"/>
/// registers its property track when its assembly loads.
/// </summary>
/// <remarks>
/// <para>
/// The registry stores factories rather than singleton instances so each <see cref="TimelinePlayer"/>
/// gets its own binder instance -- binders carry per-track state (e.g. method-call fired sets,
/// audio voice handles, animation override snapshots) that must not be shared across players.
/// <see cref="TryCreate"/> enforces this: a factory that hands out an instance it already
/// returned is rejected instead of silently sharing state.
/// </para>
/// <para>
/// A type id belongs to one name: registering a name on an id that a built-in type or another
/// name already owns throws. Leaving play mode drops every registration that references a
/// collectible assembly, so no factory, clip reader or name keeps an unloaded gameplay context
/// alive; registrations from non-collectible assemblies survive.
/// </para>
/// </remarks>
public static class TimelineRegistry
{
    private readonly record struct Registration<T>(T Value, bool Collectible);

    private sealed record PropertyTrack(
        string TypeName,
        TrackTypeId Id,
        Func<ITrackBinder> Create,
        TimelineClipBuilder Build
    );

    private static readonly object Gate = new();
    private static readonly ConcurrentDictionary<uint, Registration<Func<ITrackBinder>>> Factories = new();
    private static readonly ConditionalWeakTable<ITrackBinder, object?> IssuedBinders = new();
    private static readonly ConcurrentDictionary<string, Registration<TrackTypeId>> TypeNames = new(
        StringComparer.Ordinal
    );
    private static readonly ConcurrentDictionary<uint, Registration<Func<ITimelineMarkerHandler>>> MarkerFactories =
        new();
    private static readonly ConcurrentDictionary<string, Registration<MarkerTypeId>> MarkerTypeNames = new(
        StringComparer.Ordinal
    );

    // Property tracks of non-collectible assemblies. Their module initializers run once per
    // process, so leaving play mode restores them the way it restores the built-in binders.
    private static readonly Dictionary<string, PropertyTrack> PropertyTracks = new(StringComparer.Ordinal);

    /// <summary>
    /// Register a binder factory by <see cref="TrackTypeId"/>. The factory must construct a new
    /// binder on every call; <see cref="TryCreate"/> rejects an instance it already handed out.
    /// </summary>
    internal static void Register(TrackTypeId id, Func<ITrackBinder> factory) =>
        AddFactory(id, factory, IsCollectible(factory));

    /// <summary>
    /// Register a binder factory and associate it with an authored track-type name. Custom track
    /// types in loaded timeline documents use this name mapping to resolve their <see cref="TrackTypeId"/>.
    /// </summary>
    internal static void Register(string typeName, TrackTypeId id, Func<ITrackBinder> factory) =>
        AddTrack(typeName, id, factory, IsCollectible(factory));

    /// <summary>
    /// Convenience overload for binder types with a parameterless constructor; equivalent to
    /// <c>Register(id, () =&gt; new TBinder())</c>.
    /// </summary>
    internal static void Register<TBinder>(TrackTypeId id)
        where TBinder : ITrackBinder, new()
    {
        AddFactory(id, static () => new TBinder(), typeof(TBinder).IsCollectible);
    }

    /// <summary>
    /// Convenience overload for named custom track types with a parameterless binder
    /// constructor.
    /// </summary>
    internal static void Register<TBinder>(string typeName, TrackTypeId id)
        where TBinder : ITrackBinder, new()
    {
        AddTrack(typeName, id, static () => new TBinder(), typeof(TBinder).IsCollectible);
    }

    /// <summary>
    /// Register a complete custom track type: authored TOML name, stable type id, binder
    /// factory, and clip reader.
    /// </summary>
    internal static void RegisterTrack<TClip, TBinder>(
        string typeName,
        TrackTypeId id,
        TimelineClipReader<TClip> readClip
    )
        where TClip : TimelineClip
        where TBinder : ITrackBinder, new()
    {
        ArgumentNullException.ThrowIfNull(readClip);
        bool collectible = typeof(TBinder).IsCollectible || typeof(TClip).IsCollectible || IsCollectible(readClip);
        AddTrack(
            typeName,
            id,
            static () => new TBinder(),
            collectible,
            (clipId, start, duration, trackEntry, clipEntry) => readClip(clipId, start, duration, trackEntry, clipEntry)
        );
    }

    /// <summary>
    /// Register a property track: <typeparamref name="TBinder"/> writes a component member and
    /// its clips are read like a built-in curve track's, with keyframe values of
    /// <typeparamref name="TValue"/>, which must have a built-in reader: <c>float</c>,
    /// <c>Vector2</c>, <c>Vector3</c>, <c>Vector4</c>, <c>Quaternion</c>, <c>Color</c>,
    /// <c>bool</c> or <c>int</c>. A class marked <see cref="AnimationPropertyAttribute"/> calls
    /// this, or the overload taking a reader, from a generated module initializer with its full
    /// type name and the id the generator derives from that name.
    /// </summary>
    [EditorBrowsable(EditorBrowsableState.Never)]
    public static void RegisterPropertyTrack<TBinder, TValue>(string typeName, TrackTypeId id)
        where TBinder : ITrackBinder<TValue>, new() =>
        RegisterPropertyTrack<TBinder, TValue>(
            typeName,
            id,
            TimelineTomlLoader.BuiltInKeyReader<TValue>()
                ?? throw new ArgumentException(
                    $"'{typeof(TValue)}' has no built-in timeline key reader; an enum or asset reference track takes "
                        + "one from TimelineKeyReader.",
                    nameof(TValue)
                )
        );

    /// <summary>
    /// Register a property track whose keyframe values <paramref name="readKey"/> reads, such as
    /// an enum or an asset reference with a reader from <see cref="TimelineKeyReader"/>.
    /// </summary>
    [EditorBrowsable(EditorBrowsableState.Never)]
    public static void RegisterPropertyTrack<TBinder, TValue>(
        string typeName,
        TrackTypeId id,
        TimelineKeyReader<TValue> readKey
    )
        where TBinder : ITrackBinder<TValue>, new()
    {
        ArgumentNullException.ThrowIfNull(readKey);
        var track = new PropertyTrack(
            typeName,
            id,
            static () => new TBinder(),
            (clipId, start, duration, _, clipEntry) =>
                TimelineTomlLoader.BuildPropertyClip(readKey, clipId, start, duration, clipEntry)
        );
        bool collectible = typeof(TBinder).IsCollectible;
        lock (Gate)
        {
            AddTrack(
                track.TypeName,
                track.Id,
                track.Create,
                collectible,
                track.Build,
                TimelineTomlLoader.ValidatePropertyTrack
            );
            if (!collectible)
                PropertyTracks[typeName] = track;
        }
    }

    /// <summary>
    /// Try to construct a fresh binder for the given track type id. Every successful call
    /// returns a new instance; a factory that returns null or an instance it already returned
    /// throws <see cref="InvalidOperationException"/>.
    /// </summary>
    internal static bool TryCreate(TrackTypeId id, out ITrackBinder? binder)
    {
        if (id.IsUnbound || !Factories.TryGetValue(id.Value, out var factory))
        {
            binder = null;
            return false;
        }
        var created = factory.Value();
        if (created is null || !IssuedBinders.TryAdd(created, null))
            throw new InvalidOperationException(
                $"binder factory for TrackTypeId {id.Value} must return a new binder instance on every call"
            );
        binder = created;
        return true;
    }

    /// <summary>
    /// Construct one fresh binder per track of <paramref name="asset"/>, indexed like
    /// <see cref="TimelineDefinition.Tracks"/>. Entries are null for unbound or unregistered track types.
    /// </summary>
    internal static ITrackBinder?[] CreateBinders(TimelineDefinition asset)
    {
        var tracks = asset.Tracks;
        var binders = new ITrackBinder?[tracks.Count];
        for (int i = 0; i < binders.Length; i++)
        {
            if (TryCreate(tracks[i].TypeId, out var binder))
                binders[i] = binder;
        }
        return binders;
    }

    /// <summary>True when a binder has been registered for the given track type id.</summary>
    internal static bool IsRegistered(TrackTypeId id) => !id.IsUnbound && Factories.ContainsKey(id.Value);

    /// <summary>Try to resolve a TOML track-type name registered by user code or a plugin.</summary>
    internal static bool TryResolveTrackType(string typeName, out TrackTypeId id)
    {
        ArgumentException.ThrowIfNullOrEmpty(typeName);
        bool found = TypeNames.TryGetValue(typeName, out var registration);
        id = registration.Value;
        return found;
    }

    /// <summary>Register a marker handler factory by marker type id.</summary>
    internal static void RegisterMarker(MarkerTypeId id, Func<ITimelineMarkerHandler> factory) =>
        AddMarkerFactory(id, factory, IsCollectible(factory));

    /// <summary>Register a marker type name and handler factory.</summary>
    internal static void RegisterMarker(string typeName, MarkerTypeId id, Func<ITimelineMarkerHandler> factory) =>
        AddMarker(typeName, id, factory, IsCollectible(factory));

    /// <summary>Register a marker type with a parameterless handler.</summary>
    internal static void RegisterMarker<THandler>(string typeName, MarkerTypeId id)
        where THandler : ITimelineMarkerHandler, new()
    {
        AddMarker(typeName, id, static () => new THandler(), typeof(THandler).IsCollectible);
    }

    /// <summary>Try to construct a fresh handler for the given marker type id.</summary>
    internal static bool TryCreateMarkerHandler(MarkerTypeId id, out ITimelineMarkerHandler? handler)
    {
        if (id.IsUnbound || !MarkerFactories.TryGetValue(id.Value, out var factory))
        {
            handler = null;
            return false;
        }
        handler = factory.Value();
        return true;
    }

    /// <summary>True when a marker handler has been registered for the given marker type id.</summary>
    internal static bool IsMarkerRegistered(MarkerTypeId id) => !id.IsUnbound && MarkerFactories.ContainsKey(id.Value);

    /// <summary>Try to resolve a TOML marker-type name registered by user code or a plugin.</summary>
    internal static bool TryResolveMarkerType(string typeName, out MarkerTypeId id)
    {
        ArgumentException.ThrowIfNullOrEmpty(typeName);
        bool found = MarkerTypeNames.TryGetValue(typeName, out var registration);
        id = registration.Value;
        return found;
    }

    /// <summary>
    /// Remove every registration. Intended for test isolation; calling this in production
    /// strands every active <see cref="TimelinePlayer"/> whose tracks reference unregistered ids.
    /// Internal because production code has no legitimate reason to clear the built-in
    /// binder factory table; tests reach it through <c>InternalsVisibleTo</c>.
    /// </summary>
    internal static void Reset()
    {
        lock (Gate)
        {
            Factories.Clear();
            TypeNames.Clear();
            MarkerFactories.Clear();
            MarkerTypeNames.Clear();
            TimelineClipBuilderRegistry.ResetForTests();
        }
    }

    /// <summary>
    /// Leave play mode: drop the registrations that reference a collectible assembly, then
    /// restore the built-in binders and the property tracks of non-collectible assemblies.
    /// </summary>
    internal static void ResetForPlayExit()
    {
        lock (Gate)
        {
            RemoveCollectible(Factories);
            RemoveCollectible(TypeNames);
            RemoveCollectible(MarkerFactories);
            RemoveCollectible(MarkerTypeNames);
            TimelineClipBuilderRegistry.ResetForPlayExit();
            GeneratedTrackBinders.Register();
            foreach (PropertyTrack track in PropertyTracks.Values)
                AddTrack(
                    track.TypeName,
                    track.Id,
                    track.Create,
                    collectible: false,
                    track.Build,
                    TimelineTomlLoader.ValidatePropertyTrack
                );
        }
    }

    private static void AddFactory(TrackTypeId id, Func<ITrackBinder> factory, bool collectible)
    {
        if (id.IsUnbound)
            throw new ArgumentException("Cannot register a binder for the unbound track type id.", nameof(id));
        ArgumentNullException.ThrowIfNull(factory);
        lock (Gate)
            Factories[id.Value] = new(factory, collectible);
    }

    private static void AddTrack(
        string typeName,
        TrackTypeId id,
        Func<ITrackBinder> factory,
        bool collectible,
        TimelineClipBuilder? build = null,
        Action<IReadOnlyDictionary<string, object?>>? validateTrack = null
    )
    {
        ArgumentException.ThrowIfNullOrEmpty(typeName);
        if (IsRetiredTrackTypeName(typeName))
            throw new ArgumentException(
                $"'{typeName}' is a retired timeline track type name and cannot be registered as a custom name.",
                nameof(typeName)
            );
        if (IsBuiltInTrackTypeName(typeName))
            throw new ArgumentException(
                $"'{typeName}' is a built-in timeline track type name and cannot be registered as a custom name.",
                nameof(typeName)
            );
        lock (Gate)
        {
            string? owner = Enum.GetName((BuiltinTrackTypeId)id.Value) ?? OtherName(TypeNames, id, typeName);
            if (owner is not null)
                throw new ArgumentException(
                    $"Track type id {id.Value} already belongs to '{owner}' and cannot also be registered as "
                        + $"'{typeName}'.",
                    nameof(id)
                );
            AddFactory(id, factory, collectible);
            TypeNames[typeName] = new(id, collectible);
            if (build is not null)
                TimelineClipBuilderRegistry.Register(typeName, build, collectible, validateTrack);
        }
    }

    private static void AddMarkerFactory(MarkerTypeId id, Func<ITimelineMarkerHandler> factory, bool collectible)
    {
        if (id.IsUnbound)
            throw new ArgumentException("Cannot register a handler for the unbound marker type id.", nameof(id));
        ArgumentNullException.ThrowIfNull(factory);
        lock (Gate)
            MarkerFactories[id.Value] = new(factory, collectible);
    }

    private static void AddMarker(
        string typeName,
        MarkerTypeId id,
        Func<ITimelineMarkerHandler> factory,
        bool collectible
    )
    {
        ArgumentException.ThrowIfNullOrEmpty(typeName);
        if (IsBuiltInMarkerTypeName(typeName))
            throw new ArgumentException(
                $"'{typeName}' is a built-in timeline marker type name and cannot be registered as a custom name.",
                nameof(typeName)
            );
        lock (Gate)
        {
            string? owner = Enum.GetName((BuiltinMarkerTypeId)id.Value) ?? OtherName(MarkerTypeNames, id, typeName);
            if (owner is not null)
                throw new ArgumentException(
                    $"Marker type id {id.Value} already belongs to '{owner}' and cannot also be registered as "
                        + $"'{typeName}'.",
                    nameof(id)
                );
            AddMarkerFactory(id, factory, collectible);
            MarkerTypeNames[typeName] = new(id, collectible);
        }
    }

    private static string? OtherName<TId>(
        ConcurrentDictionary<string, Registration<TId>> names,
        TId id,
        string typeName
    )
        where TId : struct, IEquatable<TId>
    {
        foreach (var (name, registration) in names)
        {
            if (registration.Value.Equals(id) && name != typeName)
                return name;
        }
        return null;
    }

    private static void RemoveCollectible<TKey, TValue>(ConcurrentDictionary<TKey, Registration<TValue>> table)
        where TKey : notnull
    {
        foreach (var entry in table)
        {
            if (entry.Value.Collectible)
                table.TryRemove(entry);
        }
    }

    // A delegate keeps both its method's and its target's assemblies alive.
    private static bool IsCollectible(Delegate? callback) =>
        callback is not null && (callback.Method.IsCollectible || callback.Target?.GetType().IsCollectible == true);

    private static bool IsRetiredTrackTypeName(string typeName) =>
        string.Equals(typeName, "UiProperty", StringComparison.Ordinal);

    private static bool IsBuiltInTrackTypeName(string typeName) =>
        TryBuiltInTypeName<BuiltinTrackTypeId>(typeName, out _);

    private static bool IsBuiltInMarkerTypeName(string typeName) =>
        TryBuiltInTypeName<BuiltinMarkerTypeId>(typeName, out _);

    /// <summary>
    /// The built-in type <paramref name="typeName"/> names: exactly a declared member name.
    /// A number, other casing or a comma list names no built-in type.
    /// </summary>
    internal static bool TryBuiltInTypeName<TEnum>(string typeName, out TEnum id)
        where TEnum : struct, Enum
    {
        // Only a declared name matches; Enum.Parse alone would also take "7" or "A, B".
        return EnumGuards.TryGetDeclared(typeName, out id);
    }
}
