using System.Collections.Concurrent;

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
/// </para>
/// <para>
/// Spec: the design notes section 4.6 and 12.
/// </para>
/// </remarks>
public static class TimelineRegistry
{
    private static readonly ConcurrentDictionary<uint, Func<ITrackBinder>> _factories = new();
    private static readonly ConcurrentDictionary<string, TrackTypeId> _typeNames = new(StringComparer.Ordinal);
    private static readonly ConcurrentDictionary<uint, Func<ITimelineMarkerHandler>> _markerFactories = new();
    private static readonly ConcurrentDictionary<string, MarkerTypeId> _markerTypeNames = new(StringComparer.Ordinal);

    /// <summary>Register a binder factory by <see cref="TrackTypeId"/>.</summary>
    public static void Register(TrackTypeId id, Func<ITrackBinder> factory)
    {
        if (id.IsUnbound)
            throw new ArgumentException("Cannot register a binder for the unbound track type id.", nameof(id));
        ArgumentNullException.ThrowIfNull(factory);
        _factories[id.Value] = factory;
    }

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

    /// <summary>
    /// Convenience overload for binder types with a parameterless constructor; equivalent to
    /// <c>Register(id, () =&gt; new TBinder())</c>.
    /// </summary>
    public static void Register<TBinder>(TrackTypeId id) where TBinder : ITrackBinder, new()
    {
        Register(id, static () => new TBinder());
    }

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

    /// <summary>Try to construct a fresh binder for the given track type id.</summary>
    public static bool TryCreate(TrackTypeId id, out ITrackBinder? binder)
    {
        if (id.IsUnbound || !_factories.TryGetValue(id.Value, out var factory))
        {
            binder = null;
            return false;
        }
        binder = factory();
        return true;
    }

    /// <summary>True when a binder has been registered for the given track type id.</summary>
    public static bool IsRegistered(TrackTypeId id) =>
        !id.IsUnbound && _factories.ContainsKey(id.Value);

    /// <summary>Try to resolve a TOML track-type name registered by user code or a plugin.</summary>
    public static bool TryResolveTrackType(string typeName, out TrackTypeId id)
    {
        ArgumentException.ThrowIfNullOrEmpty(typeName);
        return _typeNames.TryGetValue(typeName, out id);
    }

    /// <summary>Register a marker handler factory by marker type id.</summary>
    public static void RegisterMarker(MarkerTypeId id, Func<ITimelineMarkerHandler> factory)
    {
        if (id.IsUnbound)
            throw new ArgumentException("Cannot register a handler for the unbound marker type id.", nameof(id));
        ArgumentNullException.ThrowIfNull(factory);
        _markerFactories[id.Value] = factory;
    }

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

    /// <summary>Try to resolve a TOML marker-type name registered by user code or a plugin.</summary>
    public static bool TryResolveMarkerType(string typeName, out MarkerTypeId id)
    {
        ArgumentException.ThrowIfNullOrEmpty(typeName);
        return _markerTypeNames.TryGetValue(typeName, out id);
    }

    /// <summary>
    /// Remove every registration. Intended for test isolation; calling this in production
    /// strands every active <see cref="TimelinePlayer"/> whose tracks reference unregistered ids.
    /// Internal because production code has no legitimate reason to clear the built-in
    /// binder factory table; tests reach it through <c>InternalsVisibleTo</c>.
    /// </summary>
    internal static void Reset()
    {
        ClearRegistrations();
        TimelineClipBuilderRegistry.ResetForTests();
    }

    internal static void ResetForPlayExit()
    {
        ClearRegistrations();
        TimelineClipBuilderRegistry.ResetForPlayExit();
        GeneratedTrackBinders.Register();
    }

    private static void ClearRegistrations()
    {
        _factories.Clear();
        _typeNames.Clear();
        _markerFactories.Clear();
        _markerTypeNames.Clear();
    }

    private static bool IsBuiltInTrackTypeName(string typeName) =>
        Enum.TryParse<BuiltinTrackTypeId>(typeName, ignoreCase: false, out _);

    private static bool IsBuiltInMarkerTypeName(string typeName) =>
        Enum.TryParse<BuiltinMarkerTypeId>(typeName, ignoreCase: false, out _);
}

/// <summary>Reads a typed custom timeline clip from the pre-deserialized TOML view.</summary>
public delegate TClip TimelineClipReader<out TClip>(
    TimelineClipId id,
    float startTime,
    float duration,
    IReadOnlyDictionary<string, object?> trackEntry,
    IReadOnlyDictionary<string, object?> clipEntry)
    where TClip : TimelineClip;
