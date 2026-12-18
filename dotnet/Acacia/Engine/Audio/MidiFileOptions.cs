namespace Acacia.Engine.Audio;

public readonly record struct MidiFileOptions
{
    public MidiFileOptions() { }

    public uint MaxBytes { get; init; } = 67_108_864;
    public uint MaxEvents { get; init; } = 1_048_576;
    public ushort MaxTracks { get; init; } = 1024;

    internal void Validate()
    {
        if (MaxBytes is < 14 or > 67_108_864)
            throw new ArgumentOutOfRangeException(nameof(MaxBytes));
        if (MaxEvents is 0 or > 1_048_576)
            throw new ArgumentOutOfRangeException(nameof(MaxEvents));
        if (MaxTracks == 0)
            throw new ArgumentOutOfRangeException(nameof(MaxTracks));
    }
}
