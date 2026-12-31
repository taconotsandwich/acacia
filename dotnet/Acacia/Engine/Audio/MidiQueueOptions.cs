namespace Acacia.Engine.Audio;

public readonly record struct MidiQueueOptions
{
    public MidiQueueOptions() { }

    public uint Capacity { get; init; } = 1024;
    public uint MaxBytes { get; init; } = 1_048_576;

    internal void Validate() =>
        AudioGuards.RequireParameter(
            Capacity is >= 1 and <= 65_536 && MaxBytes is >= 1 and <= 67_108_864,
            "MIDI",
            "queue requires 1..=65536 messages and 1..=67108864 bytes"
        );
}
