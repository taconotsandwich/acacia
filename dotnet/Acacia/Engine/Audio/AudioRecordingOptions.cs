namespace Acacia.Engine.Audio;

public readonly record struct AudioRecordingOptions
{
    private readonly int? _maxFrames;

    public int MaxFrames
    {
        get => _maxFrames ?? 2_880_000;
        init => _maxFrames = Unset.Store<int>(value, 2_880_000);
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
