namespace Acacia.Engine.Audio;

public readonly record struct MidiInputOptions
{
    public MidiInputOptions() { }

    public uint Capacity { get; init; } = 256;
    public uint MaxMessageBytes { get; init; } = 4096;

    internal void Validate()
    {
        if (Capacity is 0 or > 65_536)
            throw new ArgumentOutOfRangeException(nameof(Capacity));
        if (MaxMessageBytes is < 3 or > MidiMessage.MaxBytes)
            throw new ArgumentOutOfRangeException(nameof(MaxMessageBytes));
        if ((ulong)Capacity * MaxMessageBytes > 67_108_864)
            throw new ArgumentOutOfRangeException(nameof(Capacity), "MIDI input slot storage may not exceed 64 MiB.");
    }
}
