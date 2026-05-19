namespace Acacia.Engine;

/// <summary>Read-only view of events visible during the current event-buffer frame.</summary>
public readonly ref struct EventStream<TEvent> where TEvent : struct
{
    private readonly ReadOnlySpan<TEvent> _events;

    internal EventStream(ReadOnlySpan<TEvent> events)
    {
        _events = events;
    }

    public int Count => _events.Length;

    public TEvent this[int index] => _events[index];

    public ReadOnlySpan<TEvent> AsSpan() => _events;

    public ReadOnlySpan<TEvent>.Enumerator GetEnumerator() => _events.GetEnumerator();
}
