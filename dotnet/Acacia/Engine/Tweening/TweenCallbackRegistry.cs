namespace Acacia.Engine.Tweening;

/// <summary>Owns managed callback registrations until native release.</summary>
internal static class TweenCallbackRegistry
{
    private static readonly Dictionary<ulong, Entry> _callbacks = new();
    private static readonly Dictionary<TweenId, TweenPlayback> _observed = new();

    internal readonly record struct Entry(
        Action? Callback,
        TweenPlayback? Playback,
        TweenId Owner,
        bool Suppressed = false,
        TweenOutputBinding? Output = null
    );

    private static ulong _next = 1;

    internal static ulong Register(Action callback)
    {
        ArgumentNullException.ThrowIfNull(callback);
        return RegisterEntry(new(callback, null, default));
    }

    internal static ulong RegisterOutput(TweenOutputBinding output) =>
        RegisterEntry(new(null, null, default, Output: output));

    /// <summary>
    /// The managed observer for a live playback, created on first use. Null once
    /// it has retired. Reading natively first rejects a thread without the world,
    /// which is also what keeps this registry on one thread.
    /// </summary>
    internal static unsafe TweenPlayback? Observe(TweenId id)
    {
        if (!TweenNativePlayback.TryRead(id, out _))
            return null;
        if (_observed.TryGetValue(id, out var existing))
            return existing;
        var playback = new TweenPlayback(id);
        ulong observer = RegisterEntry(new(null, playback, id));
        ulong lease = 0;
        try
        {
            TweenLease.Check(
                NativeMethods.acacia_tween_playback_observe(
                    id.Session,
                    id.Index,
                    id.Generation,
                    observer,
                    (IntPtr)(&lease)
                )
            );
        }
        catch
        {
            _callbacks.Remove(observer);
            throw;
        }
        playback.Attach(lease);
        _observed.Add(id, playback);
        return playback;
    }

    private static ulong RegisterEntry(Entry entry)
    {
        if (_next == ulong.MaxValue)
            throw TweenErrors.Create(TweenError.CapacityExceeded, "Tween callback identity exhausted.");
        ulong id = _next++;
        _callbacks.Add(id, entry);
        return id;
    }

    internal static Action? Take(ulong id) => TryGet(id, true, out var entry) ? entry.Callback : null;

    internal static bool TryGet(ulong id, bool remove, out Entry entry)
    {
        if (!remove)
            return _callbacks.TryGetValue(id, out entry);
        if (!_callbacks.Remove(id, out entry))
            return false;
        Forget(entry);
        return true;
    }

    private static void Forget(in Entry entry)
    {
        if (entry.Playback is { } playback)
            _observed.Remove(playback.Id);
    }

    internal static void SetOwner(ulong id, TweenId owner)
    {
        if (_callbacks.TryGetValue(id, out var entry))
            _callbacks[id] = entry with { Owner = owner };
    }

    internal static ulong LastIssued => _next - 1;

    internal static void SuppressThrough(ulong lastIssued)
    {
        foreach (ulong id in _callbacks.Keys.Where(id => id <= lastIssued).ToArray())
            if (_callbacks[id].Output is null || _callbacks[id].Owner.IsValid)
                _callbacks[id] = _callbacks[id] with { Suppressed = true };
    }

    internal static void ReleaseThrough(ulong lastIssued, ref TweenDispatchState state)
    {
        // A reentrant reset may own records already copied into an outer batch.
        // Remove their registrations now; that batch will subsequently skip them.
        foreach (ulong id in _callbacks.Keys.Where(id => id <= lastIssued).ToArray())
        {
            if (!_callbacks.Remove(id, out var entry))
                continue;
            Forget(entry);
            if (entry.Playback is { } playback)
            {
                try
                {
                    playback.Deliver(true, ref state);
                }
                catch (Exception error)
                {
                    state.Failed(entry.Owner, error);
                }
            }
            else
                state.Released++;
        }
    }

    internal static int LiveCount => _callbacks.Count;

    internal static int ObservedCount => _observed.Count;

    internal static void ResetForPlayExit()
    {
        var entries = _callbacks.Values.ToArray();
        _callbacks.Clear();
        _observed.Clear();
        List<Exception>? failures = null;
        foreach (var entry in entries)
        {
            try
            {
                entry.Playback?.Abandon();
            }
            catch (Exception error)
            {
                (failures ??= []).Add(error);
            }
        }
        if (failures is not null)
            throw new AggregateException("Tween teardown failed.", failures);
    }

    internal static void Clear()
    {
        _callbacks.Clear();
        _observed.Clear();
        _next = 1;
    }
}
