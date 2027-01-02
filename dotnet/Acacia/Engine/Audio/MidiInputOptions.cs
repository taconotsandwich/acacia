namespace Acacia.Engine.Audio;

public readonly record struct MidiInputOptions
{
    private readonly int? _capacity;
    private readonly int? _maxMessageBytes;

    public int Capacity
    {
        get => _capacity ?? 256;
        init => _capacity = Unset.Store<int>(value, 256);
    }
    public int MaxMessageBytes
    {
        get => _maxMessageBytes ?? 4096;
        init => _maxMessageBytes = Unset.Store<int>(value, 4096);
    }

    internal void Validate() =>
        AudioGuards.RequireParameter(
            Capacity is >= 1 and <= 65_536
                && MaxMessageBytes >= 3
                && MaxMessageBytes <= MidiMessage.MaxBytes
                && (long)Capacity * MaxMessageBytes <= 67_108_864,
            "MIDI",
            "input requires 1..=65536 slots, 3..=1048576 bytes per message, and at most 64 MiB of slot storage"
        );
}
