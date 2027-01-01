namespace Acacia.Engine.Audio;

public readonly record struct AudioRecordingOptions
{
    private readonly uint? _maxFrames;

    public uint MaxFrames
    {
        get => _maxFrames ?? 2_880_000;
        init => _maxFrames = AudioUnset.Store<uint>(value, 2_880_000);
    }

    internal void Validate()
    {
        AudioGuards.RequireParameter(
            MaxFrames is >= 1 and <= 67_108_864,
            "max_frames",
            "must be positive and fit a 256 MiB PCM buffer"
        );
    }
}
