namespace Acacia.Engine.Audio;

public readonly record struct MidiInputOptions
{
    public MidiInputOptions() { }

    public uint Capacity { get; init; } = 256;
    public uint MaxMessageBytes { get; init; } = 4096;

    internal void Validate() =>
        AudioGuards.RequireParameter(
            Capacity is >= 1 and <= 65_536
                && MaxMessageBytes is >= 3 and <= MidiMessage.MaxBytes
                && (ulong)Capacity * MaxMessageBytes <= 67_108_864,
            "MIDI",
            "input requires 1..=65536 slots, 3..=1048576 bytes per message, and at most 64 MiB of slot storage"
        );
}
