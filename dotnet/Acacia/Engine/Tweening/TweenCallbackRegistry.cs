namespace Acacia.Engine.Tweening;

/// <summary>
/// Side table mapping opaque callback ids to managed delegates. The Rust side
/// stores only the id; this class owns the actual <see cref="Action"/> instance
/// until <see cref="Take"/> drains it.
/// </summary>
internal static class TweenCallbackRegistry
{
    private static readonly Dictionary<ulong, Entry> _callbacks = new();
    private readonly record struct Entry(Action Callback, Action? Suppressed, Action? Teardown, ulong Session);
    private static ulong _next = 1;

    /// <summary>
    /// Reserve a new id and store the callback. Id 0 is reserved for
    /// "no callback" so it is never returned. Wrap-around is not handled --
    /// a 64-bit counter at 1B registrations per second exhausts in 584 years.
    /// </summary>
    internal static ulong Register(Action callback, Action? suppressed = null, Action? teardown = null)
    {
        ArgumentNullException.ThrowIfNull(callback);
        ulong id = _next++;
        _callbacks[id] = new(callback, suppressed, teardown, 0);
        return id;
    }

    /// <summary>Remove and return the callback for the given id, or null when unknown or zero.</summary>
    internal static Action? Take(ulong id, bool suppressed = false)
    {
        if (id == 0) return null;
        if (_callbacks.Remove(id, out var callback))
            return suppressed ? callback.Suppressed : callback.Callback;
        return null;
    }

    internal static Action? Get(ulong id) => _callbacks.TryGetValue(id, out var entry) ? entry.Callback : null;

    internal static void SetSession(ulong id, ulong session)
    {
        if (_callbacks.TryGetValue(id, out var entry)) _callbacks[id] = entry with { Session = session };
    }

    internal static ulong LastIssued => _next - 1;

    internal static void SuppressThrough(ulong lastIssued)
    {
        foreach (ulong id in _callbacks.Keys.Where(id => id <= lastIssued).ToArray())
        {
            var entry = _callbacks[id];
            if (entry.Suppressed is null) _callbacks.Remove(id);
            else _callbacks[id] = entry with { Callback = entry.Suppressed };
        }
    }

    internal static int LiveCount => _callbacks.Count;

    internal static void ResetForPlayExit()
    {
        var entries = _callbacks.Values.ToArray();
        _callbacks.Clear();
        List<Exception>? failures = null;
        foreach (var entry in entries)
        {
            try { entry.Teardown?.Invoke(); }
            catch (Exception error) { (failures ??= []).Add(error); }
        }
        if (failures is not null) throw new AggregateException("Tween teardown failed.", failures);
    }

    internal static void Clear()
    {
        _callbacks.Clear();
        _next = 1;
    }
}
