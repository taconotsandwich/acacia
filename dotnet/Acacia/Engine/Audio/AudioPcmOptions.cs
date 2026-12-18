namespace Acacia.Engine.Audio;

public readonly record struct AudioPcmOptions
{
    public AudioPcmOptions() { }

    public uint CapacityFrames { get; init; } = 4096;

    internal void Validate()
    {
        if (CapacityFrames is 0 or > 1_048_576)
            throw new ArgumentOutOfRangeException(
                nameof(CapacityFrames),
                "PCM capacity must be in 1..=1048576 frames."
            );
    }
}
