namespace Acacia.Engine.Audio;

public readonly record struct MidiQueueOptions
{
    public MidiQueueOptions() { }

    public uint Capacity { get; init; } = 1024;
    public uint MaxBytes { get; init; } = 1_048_576;

    internal void Validate()
    {
        if (Capacity is 0 or > 65_536)
            throw new ArgumentOutOfRangeException(nameof(Capacity));
        if (MaxBytes is 0 or > 67_108_864)
            throw new ArgumentOutOfRangeException(nameof(MaxBytes));
    }
}
