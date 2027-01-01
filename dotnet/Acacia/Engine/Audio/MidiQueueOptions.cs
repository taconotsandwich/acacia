namespace Acacia.Engine.Audio;

public readonly record struct MidiQueueOptions
{
    private readonly uint? _capacity;
    private readonly uint? _maxBytes;

    public uint Capacity
    {
        get => _capacity ?? 1024;
        init => _capacity = AudioUnset.Store<uint>(value, 1024);
    }
    public uint MaxBytes
    {
        get => _maxBytes ?? 1_048_576;
        init => _maxBytes = AudioUnset.Store<uint>(value, 1_048_576);
    }

    internal void Validate() =>
        AudioGuards.RequireParameter(
            Capacity is >= 1 and <= 65_536 && MaxBytes is >= 1 and <= 67_108_864,
            "MIDI",
            "queue requires 1..=65536 messages and 1..=67108864 bytes"
        );
}
