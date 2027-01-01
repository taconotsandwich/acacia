namespace Acacia.Engine.Audio;

/// <summary>An inclusive range of keys or velocities. Unset, it is all of them, 0 to 127.</summary>
public readonly record struct MidiKeyRange
{
    private readonly byte? _high;

    public MidiKeyRange(byte low, byte high)
    {
        Low = low;
        High = high;
    }

    public byte Low { get; init; }
    public byte High
    {
        get => _high ?? 127;
        init => _high = AudioUnset.Store<byte>(value, 127);
    }

    public bool Contains(byte key) => key >= Low && key <= High;
}
