namespace Acacia.Engine;

/// <summary>
/// Manages pending async continuations. ScriptBridge ticks each <see cref="Phase"/>
/// when the engine reaches it, to evaluate the predicates of the continuations that
/// wait for that phase and resume their coroutines.
/// </summary>
/// <remarks>
/// <see cref="Add"/> is safe from any thread: it queues into its phase's <c>ToAdd</c>
/// under <c>Gate</c>, and each <see cref="Tick"/> starts by moving that queue into the
/// phase's <c>Pending</c>. A continuation added on any thread, the script thread mid-tick
/// among them, is therefore first evaluated and resumed by the script thread's next tick
/// of its phase. Only the script thread touches <c>Pending</c>.
/// </remarks>
internal static class ContinuationScheduler
{
    private static readonly object Gate = new();
    private static readonly PhaseContinuations[] Phases = [new(), new(), new()];

    internal static void Add(PendingContinuation cont)
    {
        cont.ScopeCancellationToken = ScriptContinuationScope.Token;
        lock (Gate)
        {
            Phases[(int)cont.Phase].ToAdd.Add(cont);
        }
    }

    /// <summary>Whether a continuation waits for <paramref name="phase"/>.</summary>
    internal static bool HasWaits(Phase phase)
    {
        PhaseContinuations continuations = Phases[(int)phase];
        lock (Gate)
        {
            return continuations.Pending.SlotCount > 0 || continuations.ToAdd.SlotCount > 0;
        }
    }

    internal static void Tick(Phase phase = Phase.EarlyUpdate)
    {
        PhaseContinuations continuations = Phases[(int)phase];
        ContinuationSet pending = continuations.Pending;
        lock (Gate)
        {
            continuations.ToAdd.MoveTo(pending);
        }
        try
        {
            for (int index = pending.SlotCount - 1; index >= 0; index--)
            {
                PendingContinuation? continuation = pending.At(index);
                if (continuation is null)
                    continue;
                if (
                    continuation.CancellationToken.IsCancellationRequested
                    || continuation.ScopeCancellationToken.IsCancellationRequested
                )
                {
                    pending.RemoveAt(index);
                    continue;
                }
                if (continuation.IsReady())
                {
                    pending.RemoveAt(index);
                    continuation.Invoke();
                }
            }
        }
        finally
        {
            pending.Compact();
        }
    }

    /// <summary>
    /// Remove all pending continuations associated with the given entity.
    /// Called when an entity is destroyed to prevent use-after-destroy bugs.
    /// </summary>
    internal static void PurgeEntity(ulong entityBits)
    {
        foreach (PhaseContinuations continuations in Phases)
        {
            continuations.Pending.RemoveEntity(entityBits);
            lock (Gate)
            {
                continuations.ToAdd.RemoveEntity(entityBits);
            }
        }
    }

    internal static void Clear()
    {
        foreach (PhaseContinuations continuations in Phases)
        {
            continuations.Pending.Clear();
            lock (Gate)
            {
                continuations.ToAdd.Clear();
            }
        }
    }

    private sealed class PhaseContinuations
    {
        internal ContinuationSet Pending { get; } = new();
        internal ContinuationSet ToAdd { get; } = new();
    }

    private sealed class ContinuationSet
    {
        private readonly List<Entry?> _entries = new();
        private readonly Dictionary<long, int> _positions = new();
        private readonly Dictionary<ulong, HashSet<long>> _byEntity = new();
        private long _nextId;

        internal int SlotCount => _entries.Count;

        internal void Add(PendingContinuation continuation)
        {
            long id = NextId();
            _positions.Add(id, _entries.Count);
            _entries.Add(new Entry(id, continuation));
            if (continuation.EntityBits == 0)
                return;
            if (!_byEntity.TryGetValue(continuation.EntityBits, out HashSet<long>? ids))
            {
                ids = new HashSet<long>();
                _byEntity.Add(continuation.EntityBits, ids);
            }
            ids.Add(id);
        }

        internal PendingContinuation? At(int index) => index < _entries.Count ? _entries[index]?.Continuation : null;

        internal void RemoveAt(int index)
        {
            Entry? entry = _entries[index];
            if (entry is null)
                return;
            _entries[index] = null;
            _positions.Remove(entry.Value.Id);
            RemoveEntityIndex(entry.Value);
        }

        internal void RemoveEntity(ulong entityBits)
        {
            if (entityBits == 0 || !_byEntity.Remove(entityBits, out HashSet<long>? ids))
                return;
            foreach (long id in ids)
            {
                if (!_positions.Remove(id, out int position))
                    continue;
                _entries[position] = null;
            }
        }

        internal void Compact()
        {
            if (_entries.Count == _positions.Count)
                return;
            int destination = 0;
            for (int source = 0; source < _entries.Count; source++)
            {
                Entry? entry = _entries[source];
                if (entry is null)
                    continue;
                if (destination != source)
                    _entries[destination] = entry;
                _positions[entry.Value.Id] = destination;
                destination++;
            }
            if (destination < _entries.Count)
                _entries.RemoveRange(destination, _entries.Count - destination);
        }

        internal void MoveTo(ContinuationSet destination)
        {
            foreach (Entry? entry in _entries)
            {
                if (entry is not null)
                    destination.Add(entry.Value.Continuation);
            }
            Clear();
        }

        internal void Clear()
        {
            _entries.Clear();
            _positions.Clear();
            _byEntity.Clear();
        }

        private long NextId()
        {
            _nextId = unchecked(_nextId + 1);
            if (_nextId == 0)
                _nextId = 1;
            return _nextId;
        }

        private void RemoveEntityIndex(Entry entry)
        {
            ulong entityBits = entry.Continuation.EntityBits;
            if (entityBits == 0 || !_byEntity.TryGetValue(entityBits, out HashSet<long>? ids))
                return;
            ids.Remove(entry.Id);
            if (ids.Count == 0)
                _byEntity.Remove(entityBits);
        }

        private readonly record struct Entry(long Id, PendingContinuation Continuation);
    }
}
