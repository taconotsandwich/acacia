namespace Acacia.Engine.Audio;

/// <summary>Requested buffer policy for encoded clip streams, including live decoder updates.</summary>
public readonly record struct AudioStreamBufferOptions
{
    public AudioStreamBufferOptions() { }

    public uint RingMs { get; init; } = 1500;
    public uint DecodeFrames { get; init; } = 1024;
    public uint ReadChunkBytes { get; init; } = 131072;
    public uint RefillPercent { get; init; } = 50;
    public uint PrebufferPercent { get; init; } = 25;

    internal FfiAudioStreamBufferOptions ToNative()
    {
        if (RingMs is < 1 or > 10000)
            throw new ArgumentOutOfRangeException(nameof(RingMs));
        if (DecodeFrames is < 128 or > 16384)
            throw new ArgumentOutOfRangeException(nameof(DecodeFrames));
        if (ReadChunkBytes is < 256 or > 1048576)
            throw new ArgumentOutOfRangeException(nameof(ReadChunkBytes));
        if (RefillPercent is < 1 or > 100)
            throw new ArgumentOutOfRangeException(nameof(RefillPercent));
        if (PrebufferPercent > RefillPercent)
            throw new ArgumentOutOfRangeException(nameof(PrebufferPercent));
        return new FfiAudioStreamBufferOptions
        {
            RingMs = RingMs,
            DecodeFrames = DecodeFrames,
            ReadChunkBytes = ReadChunkBytes,
            RefillPercent = RefillPercent,
            PrebufferPercent = PrebufferPercent,
        };
    }
}
