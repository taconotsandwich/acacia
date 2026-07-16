namespace Acacia.Engine.Tweening;

/// <summary>
/// Side table mapping opaque callback ids to managed delegates. The Rust side
/// stores only the id; this class owns the actual <see cref="Action"/> instance
/// until <see cref="Take"/> drains it.
/// </summary>
internal static class TweenCallbackRegistry
{
    private static readonly Dictionary<ulong, Action> _callbacks = new();
    private static ulong _next = 1;

    /// <summary>
    /// Reserve a new id and store the callback. Id 0 is reserved for
    /// "no callback" so it is never returned. Wrap-around is not handled --
    /// a 64-bit counter at 1B registrations per second exhausts in 584 years.
    /// </summary>
    internal static ulong Register(Action callback)
    {
        ArgumentNullException.ThrowIfNull(callback);
        ulong id = _next++;
        _callbacks[id] = callback;
        return id;
    }

    /// <summary>Remove and return the callback for the given id, or null when unknown or zero.</summary>
    internal static Action? Take(ulong id)
    {
        if (id == 0) return null;
        if (_callbacks.Remove(id, out var callback))
            return callback;
        return null;
    }

    internal static int LiveCount => _callbacks.Count;

    internal static void ResetForPlayExit()
    {
        _callbacks.Clear();
    }

    internal static void Clear()
    {
        _callbacks.Clear();
        _next = 1;
    }
}
