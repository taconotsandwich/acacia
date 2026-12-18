namespace Acacia.Engine.Audio;

public readonly record struct AudioFileRecordingOptions
{
    public AudioFileRecordingOptions() { }

    public AudioCaptureFormat Format { get; init; } = AudioCaptureFormat.Float32;
    public uint BufferMs { get; init; } = 1000;
    public ulong MaxFrames { get; init; } = 2_880_000;

    internal void Validate()
    {
        EnumGuards.ThrowIfUndefined(Format, nameof(Format));
        if (BufferMs is 0 or > 10_000)
            throw new ArgumentOutOfRangeException(nameof(BufferMs), "Queue duration must be in 1..=10000 ms.");
        if (MaxFrames == 0 || MaxFrames > (uint.MaxValue - 60ul) / (Format == AudioCaptureFormat.Int16 ? 2ul : 4ul))
            throw new ArgumentOutOfRangeException(
                nameof(MaxFrames),
                "Frames must fit a positive RIFF WAVE file at the source channel count."
            );
    }
}
