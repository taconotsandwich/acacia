namespace Acacia.Engine.Audio;

public readonly record struct AudioRecordingOptions
{
    public AudioRecordingOptions() { }

    public uint MaxFrames { get; init; } = 2_880_000;

    internal void Validate()
    {
        AudioGuards.RequireParameter(
            MaxFrames is >= 1 and <= 67_108_864,
            "max_frames",
            "must be positive and fit a 256 MiB PCM buffer"
        );
    }
}
