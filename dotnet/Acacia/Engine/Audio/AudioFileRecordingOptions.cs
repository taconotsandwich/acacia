namespace Acacia.Engine.Audio;

public readonly record struct AudioFileRecordingOptions
{
    private readonly AudioCaptureFormat? _format;
    private readonly uint? _bufferMs;
    private readonly ulong? _maxFrames;

    public AudioCaptureFormat Format
    {
        get => _format ?? AudioCaptureFormat.Float32;
        init => _format = AudioUnset.Store(value, AudioCaptureFormat.Float32);
    }
    public uint BufferMs
    {
        get => _bufferMs ?? 1000;
        init => _bufferMs = AudioUnset.Store<uint>(value, 1000);
    }
    public ulong MaxFrames
    {
        get => _maxFrames ?? 2_880_000;
        init => _maxFrames = AudioUnset.Store<ulong>(value, 2_880_000);
    }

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
