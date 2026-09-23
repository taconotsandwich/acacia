using System.Collections.Concurrent;
using System.Runtime.CompilerServices;

namespace Acacia.Engine.Timeline;

/// <summary>
/// Process-wide registry mapping <see cref="TrackTypeId"/>s to <see cref="ITrackBinder"/>
/// factories. The generated <c>GeneratedTrackBinders.Register</c> entry point populates the
/// built-in track types at startup; plugins and user code register custom track types via the
/// <c>Register</c> overloads.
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
/// Spec: the design notes section 4.6 and 12.
/// </para>
/// </remarks>
public static class TimelineRegistry
{
    private static readonly ConcurrentDictionary<uint, Func<ITrackBinder>> _factories = new();
    private static readonly ConditionalWeakTable<ITrackBinder, object?> _issuedBinders = new();
#if ACACIA_EDITOR
    private static readonly ConcurrentDictionary<string, TrackTypeId> _typeNames = new(StringComparer.Ordinal);
#endif
    private static readonly ConcurrentDictionary<uint, Func<ITimelineMarkerHandler>> _markerFactories = new();
#if ACACIA_EDITOR
    private static readonly ConcurrentDictionary<string, MarkerTypeId> _markerTypeNames = new(StringComparer.Ordinal);
#endif

    /// <summary>
    /// Register a binder factory by <see cref="TrackTypeId"/>. The factory must construct a new
    /// binder on every call; <see cref="TryCreate"/> rejects an instance it already handed out.
    /// </summary>
    public static void Register(TrackTypeId id, Func<ITrackBinder> factory)
    {
        if (id.IsUnbound)
            throw new ArgumentException("Cannot register a binder for the unbound track type id.", nameof(id));
        ArgumentNullException.ThrowIfNull(factory);
        _factories[id.Value] = factory;
    }

#if ACACIA_EDITOR
    /// <summary>
    /// Register a binder factory and associate it with a TOML track-type name. Custom track
    /// types loaded from text use this name mapping to resolve their <see cref="TrackTypeId"/>.
    /// </summary>
    public static void Register(string typeName, TrackTypeId id, Func<ITrackBinder> factory)
    {
        ArgumentException.ThrowIfNullOrEmpty(typeName);
        if (IsBuiltInTrackTypeName(typeName))
            throw new ArgumentException(
                $"'{typeName}' is a built-in timeline track type name and cannot be registered as a custom name.",
                nameof(typeName));
        Register(id, factory);
        _typeNames[typeName] = id;
    }
#endif

    /// <summary>
    /// Convenience overload for binder types with a parameterless constructor; equivalent to
    /// <c>Register(id, () =&gt; new TBinder())</c>.
    /// </summary>
    public static void Register<TBinder>(TrackTypeId id) where TBinder : ITrackBinder, new()
    {
        Register(id, static () => new TBinder());
    }

#if ACACIA_EDITOR
    /// <summary>
    /// Convenience overload for named custom track types with a parameterless binder
    /// constructor.
    /// </summary>
    public static void Register<TBinder>(string typeName, TrackTypeId id) where TBinder : ITrackBinder, new()
    {
        Register(typeName, id, static () => new TBinder());
    }

    /// <summary>
    /// Register a complete custom track type: authored TOML name, stable type id, binder
    /// factory, and clip reader.
    /// </summary>
    public static void RegisterTrack<TClip, TBinder>(
        string typeName,
        TrackTypeId id,
        TimelineClipReader<TClip> readClip)
        where TClip : TimelineClip
        where TBinder : ITrackBinder, new()
    {
        ArgumentNullException.ThrowIfNull(readClip);
        Register<TBinder>(typeName, id);
        TimelineClipBuilderRegistry.Register(typeName, (clipId, start, duration, trackEntry, clipEntry) =>
            readClip(clipId, start, duration, trackEntry, clipEntry));
    }
#endif

    /// <summary>
    /// Try to construct a fresh binder for the given track type id. Every successful call
    /// returns a new instance; a factory that returns null or an instance it already returned
    /// throws <see cref="InvalidOperationException"/>.
    /// </summary>
    public static bool TryCreate(TrackTypeId id, out ITrackBinder? binder)
    {
        if (id.IsUnbound || !_factories.TryGetValue(id.Value, out var factory))
        {
            binder = null;
            return false;
        }
        var created = factory();
        if (created is null || !_issuedBinders.TryAdd(created, null))
            throw new InvalidOperationException(
                $"binder factory for TrackTypeId {id.Value} must return a new binder instance on every call");
        binder = created;
        return true;
    }

    /// <summary>
    /// Construct one fresh binder per track of <paramref name="asset"/>, indexed like
    /// <see cref="TimelineAsset.Tracks"/>. Entries are null for unbound or unregistered track types.
    /// </summary>
    internal static ITrackBinder?[] CreateBinders(TimelineAsset asset)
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
    public static bool IsRegistered(TrackTypeId id) =>
        !id.IsUnbound && _factories.ContainsKey(id.Value);

#if ACACIA_EDITOR
    /// <summary>Try to resolve a TOML track-type name registered by user code or a plugin.</summary>
    public static bool TryResolveTrackType(string typeName, out TrackTypeId id)
    {
        ArgumentException.ThrowIfNullOrEmpty(typeName);
        return _typeNames.TryGetValue(typeName, out id);
    }
#endif

    /// <summary>Register a marker handler factory by marker type id.</summary>
    public static void RegisterMarker(MarkerTypeId id, Func<ITimelineMarkerHandler> factory)
    {
        if (id.IsUnbound)
            throw new ArgumentException("Cannot register a handler for the unbound marker type id.", nameof(id));
        ArgumentNullException.ThrowIfNull(factory);
        _markerFactories[id.Value] = factory;
    }

#if ACACIA_EDITOR
    /// <summary>Register a marker type name and handler factory.</summary>
    public static void RegisterMarker(string typeName, MarkerTypeId id, Func<ITimelineMarkerHandler> factory)
    {
        ArgumentException.ThrowIfNullOrEmpty(typeName);
        if (IsBuiltInMarkerTypeName(typeName))
            throw new ArgumentException(
                $"'{typeName}' is a built-in timeline marker type name and cannot be registered as a custom name.",
                nameof(typeName));
        RegisterMarker(id, factory);
        _markerTypeNames[typeName] = id;
    }

    /// <summary>Register a marker type with a parameterless handler.</summary>
    public static void RegisterMarker<THandler>(string typeName, MarkerTypeId id)
        where THandler : ITimelineMarkerHandler, new()
    {
        RegisterMarker(typeName, id, static () => new THandler());
    }
#endif

    /// <summary>Try to construct a fresh handler for the given marker type id.</summary>
    public static bool TryCreateMarkerHandler(MarkerTypeId id, out ITimelineMarkerHandler? handler)
    {
        if (id.IsUnbound || !_markerFactories.TryGetValue(id.Value, out var factory))
        {
            handler = null;
            return false;
        }
        handler = factory();
        return true;
    }

    /// <summary>True when a marker handler has been registered for the given marker type id.</summary>
    public static bool IsMarkerRegistered(MarkerTypeId id) =>
        !id.IsUnbound && _markerFactories.ContainsKey(id.Value);

#if ACACIA_EDITOR
    /// <summary>Try to resolve a TOML marker-type name registered by user code or a plugin.</summary>
    public static bool TryResolveMarkerType(string typeName, out MarkerTypeId id)
    {
        ArgumentException.ThrowIfNullOrEmpty(typeName);
        return _markerTypeNames.TryGetValue(typeName, out id);
    }
#endif

    /// <summary>
    /// Remove every registration. Intended for test isolation; calling this in production
    /// strands every active <see cref="TimelinePlayer"/> whose tracks reference unregistered ids.
    /// Internal because production code has no legitimate reason to clear the built-in
    /// binder factory table; tests reach it through <c>InternalsVisibleTo</c>.
    /// </summary>
    internal static void Reset()
    {
        ClearRegistrations();
#if ACACIA_EDITOR
        TimelineClipBuilderRegistry.ResetForTests();
#endif
    }

    internal static void ResetForPlayExit()
    {
        ClearRegistrations();
#if ACACIA_EDITOR
        TimelineClipBuilderRegistry.ResetForPlayExit();
#endif
        GeneratedTrackBinders.Register();
    }

    private static void ClearRegistrations()
    {
        _factories.Clear();
#if ACACIA_EDITOR
        _typeNames.Clear();
#endif
        _markerFactories.Clear();
#if ACACIA_EDITOR
        _markerTypeNames.Clear();
#endif
    }

#if ACACIA_EDITOR
    private static bool IsBuiltInTrackTypeName(string typeName) =>
        TryBuiltInTypeName<BuiltinTrackTypeId>(typeName, out _);

    private static bool IsBuiltInMarkerTypeName(string typeName) =>
        TryBuiltInTypeName<BuiltinMarkerTypeId>(typeName, out _);

    /// <summary>
    /// The built-in type <paramref name="typeName"/> names: exactly a declared member name.
    /// A number, other casing or a comma list names no built-in type.
    /// </summary>
    internal static bool TryBuiltInTypeName<TEnum>(string typeName, out TEnum id) where TEnum : struct, Enum
    {
        // Enum.IsDefined compares a string with the declared names only; Enum.Parse
        // alone would also take "7" or "A, B".
        bool declared = Enum.IsDefined(typeof(TEnum), typeName);
        id = declared ? Enum.Parse<TEnum>(typeName) : default;
        return declared;
    }
#endif
}

#if ACACIA_EDITOR
/// <summary>Reads a typed custom timeline clip from the pre-deserialized TOML view.</summary>
public delegate TClip TimelineClipReader<out TClip>(
    TimelineClipId id,
    float startTime,
    float duration,
    IReadOnlyDictionary<string, object?> trackEntry,
    IReadOnlyDictionary<string, object?> clipEntry)
    where TClip : TimelineClip;
#endif
