namespace Acacia.Engine;

/// <summary>
/// Manages pending async continuations. Ticked once per frame from ScriptBridge
/// to evaluate predicates and resume waiting coroutines.
/// </summary>
/// <remarks>
/// <see cref="Add"/> is safe from any thread: it queues into <c>ToAdd</c> under
/// <c>Gate</c>, and each <see cref="Tick"/> starts by moving that queue into
/// <c>Pending</c>. A continuation added on any thread, the script thread mid-tick
/// among them, is therefore first evaluated and resumed by the script thread's
/// next tick. Only the script thread touches <c>Pending</c>.
/// </remarks>
internal static class ContinuationScheduler
{
    private static readonly object Gate = new();
    private static readonly ContinuationSet Pending = new();
    private static readonly ContinuationSet ToAdd = new();

    internal static void Add(PendingContinuation cont)
    {
        cont.ScopeCancellationToken = ScriptContinuationScope.Token;
        lock (Gate)
        {
            ToAdd.Add(cont);
        }
    }

    internal static void Tick()
    {
        lock (Gate)
        {
            ToAdd.MoveTo(Pending);
        }
        try
        {
            for (int index = Pending.SlotCount - 1; index >= 0; index--)
            {
                PendingContinuation? continuation = Pending.At(index);
                if (continuation is null)
                    continue;
                if (
                    continuation.CancellationToken.IsCancellationRequested
                    || continuation.ScopeCancellationToken.IsCancellationRequested
                )
                {
                    Pending.RemoveAt(index);
                    continue;
                }
                if (continuation.IsReady())
                {
                    Pending.RemoveAt(index);
                    continuation.Invoke();
                }
            }
        }
        finally
        {
            Pending.Compact();
        }
    }

    /// <summary>
    /// Remove all pending continuations associated with the given entity.
    /// Called when an entity is destroyed to prevent use-after-destroy bugs.
    /// </summary>
    internal static void PurgeEntity(ulong entityBits)
    {
        Pending.RemoveEntity(entityBits);
        lock (Gate)
        {
            ToAdd.RemoveEntity(entityBits);
        }
    }

    internal static void Clear()
    {
        Pending.Clear();
        lock (Gate)
        {
            ToAdd.Clear();
        }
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
