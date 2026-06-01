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

    /// <summary>
    /// Remove every registration. Intended for test isolation; calling this in production
    /// strands every active <see cref="TimelinePlayer"/> whose tracks reference unregistered ids.
    /// Internal because production code has no legitimate reason to clear the built-in
    /// binder factory table; tests reach it through <c>InternalsVisibleTo</c>.
    /// </summary>
    internal static void Reset()
    {
        _factories.Clear();
        _typeNames.Clear();
    }
}
