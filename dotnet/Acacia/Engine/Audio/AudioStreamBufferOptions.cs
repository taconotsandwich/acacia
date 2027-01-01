namespace Acacia.Engine.Audio;

/// <summary>Requested buffer policy for encoded clip streams, including live decoder updates.</summary>
public readonly record struct AudioStreamBufferOptions
{
    private readonly uint? _ringMs;
    private readonly uint? _decodeFrames;
    private readonly uint? _readChunkBytes;
    private readonly uint? _refillPercent;
    private readonly uint? _prebufferPercent;

    public uint RingMs
    {
        get => _ringMs ?? 1500;
        init => _ringMs = AudioUnset.Store<uint>(value, 1500);
    }
    public uint DecodeFrames
    {
        get => _decodeFrames ?? 1024;
        init => _decodeFrames = AudioUnset.Store<uint>(value, 1024);
    }
    public uint ReadChunkBytes
    {
        get => _readChunkBytes ?? 131072;
        init => _readChunkBytes = AudioUnset.Store<uint>(value, 131072);
    }
    public uint RefillPercent
    {
        get => _refillPercent ?? 50;
        init => _refillPercent = AudioUnset.Store<uint>(value, 50);
    }
    public uint PrebufferPercent
    {
        get => _prebufferPercent ?? 25;
        init => _prebufferPercent = AudioUnset.Store<uint>(value, 25);
    }

    internal FfiAudioStreamBufferOptions ToNative()
    {
        AudioGuards.RequireParameter(RingMs is >= 1 and <= 10000, "stream_ring_ms", "must be in 1..=10000");
        AudioGuards.RequireParameter(
            DecodeFrames is >= 128 and <= 16384,
            "stream_decode_frames",
            "must be in 128..=16384"
        );
        AudioGuards.RequireParameter(
            ReadChunkBytes is >= 256 and <= 1048576,
            "stream_read_chunk_bytes",
            "must be in 256..=1048576"
        );
        AudioGuards.RequireParameter(RefillPercent is >= 1 and <= 100, "stream_refill_percent", "must be in 1..=100");
        AudioGuards.RequireParameter(
            PrebufferPercent <= RefillPercent,
            "stream_prebuffer_percent",
            "must be in 0..=stream_refill_percent"
        );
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
