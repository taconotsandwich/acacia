namespace Acacia.Engine.Tweening;

/// <summary>Owns managed callback registrations until native release.</summary>
internal static class TweenCallbackRegistry
{
    private static readonly Dictionary<ulong, Entry> _callbacks = new();
    internal readonly record struct Entry(Action? Callback, TweenPlayback? Playback, TweenId Owner, bool Suppressed = false);
    private static ulong _next = 1;

    internal static ulong Register(Action callback)
    {
        ArgumentNullException.ThrowIfNull(callback);
        return RegisterEntry(new(callback, null, default));
    }

    internal static ulong RegisterPlayback(TweenPlayback playback) => RegisterEntry(new(null, playback, default));

    private static ulong RegisterEntry(Entry entry)
    {
        if (_next == ulong.MaxValue) throw new InvalidOperationException("Tween callback identity exhausted.");
        ulong id = _next++;
        _callbacks.Add(id, entry);
        return id;
    }

    internal static Action? Take(ulong id) => TryGet(id, true, out var entry) ? entry.Callback : null;

    internal static bool TryGet(ulong id, bool remove, out Entry entry) => remove
        ? _callbacks.Remove(id, out entry) : _callbacks.TryGetValue(id, out entry);

    internal static void SetOwner(ulong id, TweenId owner)
    {
        if (_callbacks.TryGetValue(id, out var entry)) _callbacks[id] = entry with { Owner = owner };
    }

    internal static ulong LastIssued => _next - 1;

    internal static void SuppressThrough(ulong lastIssued)
    {
        foreach (ulong id in _callbacks.Keys.Where(id => id <= lastIssued).ToArray())
            _callbacks[id] = _callbacks[id] with { Suppressed = true };
    }

    internal static int LiveCount => _callbacks.Count;

    internal static void ResetForPlayExit()
    {
        var entries = _callbacks.Values.ToArray();
        _callbacks.Clear();
        List<Exception>? failures = null;
        foreach (var entry in entries)
        {
            try { entry.Playback?.Abandon(); }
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
