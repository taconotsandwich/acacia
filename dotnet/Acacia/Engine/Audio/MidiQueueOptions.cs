namespace Acacia.Engine.Audio;

public readonly record struct MidiQueueOptions
{
    private readonly int? _capacity;
    private readonly int? _maxBytes;

    public int Capacity
    {
        get => _capacity ?? 1024;
        init => _capacity = Unset.Store<int>(value, 1024);
    }
    public int MaxBytes
    {
        get => _maxBytes ?? 1_048_576;
        init => _maxBytes = Unset.Store<int>(value, 1_048_576);
    }

    internal void Validate() =>
        AudioGuards.RequireParameter(
            Capacity is >= 1 and <= 65_536 && MaxBytes is >= 1 and <= 67_108_864,
            "MIDI",
            "queue requires 1..=65536 messages and 1..=67108864 bytes"
        );
}
