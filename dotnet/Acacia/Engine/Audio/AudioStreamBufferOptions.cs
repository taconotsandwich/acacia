namespace Acacia.Engine.Audio;

/// <summary>Requested buffer policy for encoded clip streams, including live decoder updates.</summary>
public readonly record struct AudioStreamBufferOptions
{
    private readonly int? _ringMs;
    private readonly int? _decodeFrames;
    private readonly int? _readChunkBytes;
    private readonly int? _refillPercent;
    private readonly int? _prebufferPercent;

    public int RingMs
    {
        get => _ringMs ?? 1500;
        init => _ringMs = Unset.Store<int>(value, 1500);
    }
    public int DecodeFrames
    {
        get => _decodeFrames ?? 1024;
        init => _decodeFrames = Unset.Store<int>(value, 1024);
    }
    public int ReadChunkBytes
    {
        get => _readChunkBytes ?? 131072;
        init => _readChunkBytes = Unset.Store<int>(value, 131072);
    }
    public int RefillPercent
    {
        get => _refillPercent ?? 50;
        init => _refillPercent = Unset.Store<int>(value, 50);
    }
    public int PrebufferPercent
    {
        get => _prebufferPercent ?? 25;
        init => _prebufferPercent = Unset.Store<int>(value, 25);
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
            PrebufferPercent >= 0 && PrebufferPercent <= RefillPercent,
            "stream_prebuffer_percent",
            "must be in 0..=stream_refill_percent"
        );
        return new FfiAudioStreamBufferOptions
        {
            RingMs = (uint)RingMs,
            DecodeFrames = (uint)DecodeFrames,
            ReadChunkBytes = (uint)ReadChunkBytes,
            RefillPercent = (uint)RefillPercent,
            PrebufferPercent = (uint)PrebufferPercent,
        };
    }
}
