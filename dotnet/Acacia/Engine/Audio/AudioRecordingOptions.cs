namespace Acacia.Engine.Audio;

public readonly record struct AudioRecordingOptions
{
    public AudioRecordingOptions() { }

    public uint MaxFrames { get; init; } = 2_880_000;

    internal void Validate()
    {
        if (MaxFrames is 0 or > 67_108_864)
            throw new ArgumentOutOfRangeException(
                nameof(MaxFrames),
                "Recording must fit a positive 256 MiB PCM buffer at the source channel count."
            );
    }
}
