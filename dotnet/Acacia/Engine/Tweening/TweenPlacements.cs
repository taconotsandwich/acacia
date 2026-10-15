namespace Acacia.Engine.Tweening;

// Immutable prefix chunks keep Append/Join/Insert bounded. Preparation and
// serialization materialize authored order once for each retained composition.
internal sealed class TweenPlacements
{
    private const int ChunkSize = 32;
    internal static TweenPlacements Empty { get; } = new([]);
    private readonly TweenPlacements? _previous;
    private readonly TweenClip.Placement[] _entries;
    private readonly int _length;
    private TweenClip.Placement[]? _flat;

    internal TweenPlacements(TweenClip.Placement[] entries)
    { _entries = entries; _length = entries.Length; }

    private TweenPlacements(TweenPlacements? previous, TweenClip.Placement[] entries, int length)
    { _previous = previous; _entries = entries; _length = length; }

    internal TweenPlacements Append(TweenClip.Placement placement)
    {
        bool extend = _entries.Length < ChunkSize;
        var entries = new TweenClip.Placement[extend ? _entries.Length + 1 : 1];
        if (extend) _entries.CopyTo(entries, 0);
        entries[^1] = placement;
        return new(extend ? _previous : this, entries, checked(_length + 1));
    }

    internal TweenClip.Placement[] Items
    {
        get
        {
            if (_previous is null) return _entries;
            var existing = Volatile.Read(ref _flat);
            if (existing is not null) return existing;
            var entries = new TweenClip.Placement[_length];
            int offset = _length;
            for (TweenPlacements? chunk = this; chunk is not null; chunk = chunk._previous)
            {
                offset -= chunk._entries.Length;
                chunk._entries.CopyTo(entries, offset);
            }
            return Interlocked.CompareExchange(ref _flat, entries, null) ?? entries;
        }
    }
}
