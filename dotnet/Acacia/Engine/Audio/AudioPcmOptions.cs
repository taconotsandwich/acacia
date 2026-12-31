namespace Acacia.Engine.Audio;

public readonly record struct AudioPcmOptions
{
    public AudioPcmOptions() { }

    public uint CapacityFrames { get; init; } = 4096;

    internal void Validate()
    {
        AudioGuards.RequireParameter(
            CapacityFrames is >= 1 and <= 1_048_576,
            "capacity_frames",
            "must be in 1..=1048576"
        );
    }
}
