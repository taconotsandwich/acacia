namespace Acacia.Engine.Tweening;

/// <summary>Owns managed callback registrations until native release.</summary>
internal static class TweenCallbackRegistry
{
    private static readonly Dictionary<ulong, Entry> Callbacks = new();
    private static readonly Dictionary<TweenId, TweenPlayback> Observed = new();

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
        if (Observed.TryGetValue(id, out var existing))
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
            Callbacks.Remove(observer);
            throw;
        }
        playback.Attach(lease);
        Observed.Add(id, playback);
        return playback;
    }

    private static ulong RegisterEntry(Entry entry)
    {
        if (_next == ulong.MaxValue)
            throw TweenErrors.Create(TweenError.CapacityExceeded, "Tween callback identity exhausted.");
        ulong id = _next++;
        Callbacks.Add(id, entry);
        return id;
    }

    internal static Action? Take(ulong id) => TryGet(id, true, out var entry) ? entry.Callback : null;

    internal static bool TryGet(ulong id, bool remove, out Entry entry)
    {
        if (!remove)
            return Callbacks.TryGetValue(id, out entry);
        if (!Callbacks.Remove(id, out entry))
            return false;
        Forget(entry);
        return true;
    }

    private static void Forget(in Entry entry)
    {
        if (entry.Playback is { } playback)
            Observed.Remove(playback.Id);
    }

    internal static void SetOwner(ulong id, TweenId owner)
    {
        if (Callbacks.TryGetValue(id, out var entry))
            Callbacks[id] = entry with { Owner = owner };
    }

    internal static ulong LastIssued => _next - 1;

    internal static void SuppressThrough(ulong lastIssued)
    {
        foreach (ulong id in Callbacks.Keys.Where(id => id <= lastIssued).ToArray())
            if (Callbacks[id].Output is null || Callbacks[id].Owner.IsValid)
                Callbacks[id] = Callbacks[id] with { Suppressed = true };
    }

    internal static void ReleaseThrough(ulong lastIssued, ref TweenDispatchState state)
    {
        // A reentrant reset may own records already copied into an outer batch.
        // Remove their registrations now; that batch will subsequently skip them.
        foreach (ulong id in Callbacks.Keys.Where(id => id <= lastIssued).ToArray())
        {
            if (!Callbacks.Remove(id, out var entry))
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

    internal static int LiveCount => Callbacks.Count;

    internal static int ObservedCount => Observed.Count;

    internal static void ResetForPlayExit()
    {
        var entries = Callbacks.Values.ToArray();
        Callbacks.Clear();
        Observed.Clear();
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
        Callbacks.Clear();
        Observed.Clear();
        _next = 1;
    }
}
