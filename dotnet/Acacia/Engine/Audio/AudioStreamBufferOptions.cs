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
