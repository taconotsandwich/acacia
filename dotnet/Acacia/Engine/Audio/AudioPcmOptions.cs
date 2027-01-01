namespace Acacia.Engine.Audio;

public readonly record struct AudioPcmOptions
{
    private readonly uint? _capacityFrames;

    public uint CapacityFrames
    {
        get => _capacityFrames ?? 4096;
        init => _capacityFrames = AudioUnset.Store<uint>(value, 4096);
    }

    internal void Validate()
    {
        AudioGuards.RequireParameter(
            CapacityFrames is >= 1 and <= 1_048_576,
            "capacity_frames",
            "must be in 1..=1048576"
        );
    }
}
