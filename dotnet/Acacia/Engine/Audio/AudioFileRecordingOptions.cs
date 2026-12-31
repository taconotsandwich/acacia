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
        AudioGuards.RequireParameter(
            MaxFrames != 0 && MaxFrames <= (uint.MaxValue - 60ul) / (Format == AudioCaptureFormat.Int16 ? 2ul : 4ul),
            "file_recording",
            "max_frames must be positive and fit a RIFF WAVE file"
        );
        AudioGuards.RequireParameter(
            BufferMs is >= 1 and <= 10_000,
            "file_recording",
            "buffer_ms must be in 1..=10000"
        );
    }
}
