namespace Acacia.Engine.Tweening;

// Immutable prefix chunks keep Append/Join/Insert bounded. Preparation and
// serialization materialize authored order once for each retained composition.
internal sealed class TweenPlacements
{
    private const int ChunkSize = 32;
    internal static TweenPlacements Empty { get; } = new([]);
    private readonly Chunk? _tail;

    // A later composition retains structural chunks, never this derived cache.
    private TweenClip.Placement[]? _flat;

    private sealed class Chunk(Chunk? previous, TweenClip.Placement[] entries, int length)
    {
        internal readonly Chunk? Previous = previous;
        internal readonly TweenClip.Placement[] Entries = entries;
        internal readonly int Length = length;
    }

    internal TweenPlacements(TweenClip.Placement[] entries)
    {
        _tail = entries.Length == 0 ? null : new(null, entries, entries.Length);
    }

    private TweenPlacements(Chunk tail) => _tail = tail;

    internal TweenPlacements Append(TweenClip.Placement placement)
    {
        int count = _tail?.Entries.Length ?? 0;
        bool extend = count < ChunkSize;
        var entries = new TweenClip.Placement[extend ? count + 1 : 1];
        if (extend)
            _tail?.Entries.CopyTo(entries, 0);
        entries[^1] = placement;
        return new(new Chunk(extend ? _tail?.Previous : _tail, entries, checked((_tail?.Length ?? 0) + 1)));
    }

    internal TweenClip.Placement[] Items
    {
        get
        {
            if (_tail is not { } tail)
                return [];
            if (tail.Previous is null)
                return tail.Entries;
            var existing = Volatile.Read(ref _flat);
            if (existing is not null)
                return existing;
            var entries = new TweenClip.Placement[tail.Length];
            int offset = tail.Length;
            for (Chunk? chunk = tail; chunk is not null; chunk = chunk.Previous)
            {
                offset -= chunk.Entries.Length;
                chunk.Entries.CopyTo(entries, offset);
            }
            return Interlocked.CompareExchange(ref _flat, entries, null) ?? entries;
        }
    }
}
