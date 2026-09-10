
namespace Acacia.Engine;

/// <summary>
/// Manages pending async continuations. Ticked once per frame from ScriptBridge
/// to evaluate predicates and resume waiting coroutines.
/// </summary>
internal static class ContinuationScheduler
{
    private static readonly ContinuationSet Pending = new();
    private static readonly ContinuationSet ToAdd = new();
    private static bool _ticking;

    internal static void Add(PendingContinuation cont)
    {
        cont.ScopeCancellationToken = ScriptContinuationScope.Token;
        if (_ticking)
            ToAdd.Add(cont);
        else
            Pending.Add(cont);
    }

    internal static void Tick()
    {
        _ticking = true;
        try
        {
            for (int index = Pending.SlotCount - 1; index >= 0; index--)
            {
                PendingContinuation? continuation = Pending.At(index);
                if (continuation is null)
                    continue;
                if (continuation.CancellationToken.IsCancellationRequested ||
                    continuation.ScopeCancellationToken.IsCancellationRequested)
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
            _ticking = false;
            Pending.Compact();
            ToAdd.MoveTo(Pending);
        }
    }

    /// <summary>
    /// Remove all pending continuations associated with the given entity.
    /// Called when an entity is destroyed to prevent use-after-destroy bugs.
    /// </summary>
    internal static void PurgeEntity(ulong entityBits)
    {
        Pending.RemoveEntity(entityBits);
        ToAdd.RemoveEntity(entityBits);
    }

    internal static void Clear()
    {
        Pending.Clear();
        ToAdd.Clear();
        _ticking = false;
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

        internal PendingContinuation? At(int index) =>
            index < _entries.Count ? _entries[index]?.Continuation : null;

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

internal sealed class PendingContinuation
{
    private readonly Func<bool> _predicate;
    private Action? _callback;

    /// <summary>Entity this continuation is bound to (0 = unbound).</summary>
    public ulong EntityBits { get; }

    /// <summary>Cancellation token for early termination.</summary>
    public CancellationToken CancellationToken { get; }
    internal CancellationToken ScopeCancellationToken { get; set; }

    public PendingContinuation(Func<bool> predicate, ulong entityBits = 0,
        CancellationToken ct = default)
    {
        _predicate = predicate;
        EntityBits = entityBits;
        CancellationToken = ct;
    }

    public bool IsReady() => _predicate();

    public void Register(Action callback) => _callback = callback;

    public void Invoke() => _callback?.Invoke();
}
