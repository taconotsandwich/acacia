namespace Acacia.Engine;

/// <summary>Buffer policy for future encoded clip streams, including streams reopened by seeking or changing loops.</summary>
public readonly record struct AudioStreamBufferOptions
{
    public AudioStreamBufferOptions() { }
    public uint RingMs { get; init; } = 1500;
    public uint DecodeFrames { get; init; } = 1024;
    public uint RefillPercent { get; init; } = 50;
    public uint PrebufferPercent { get; init; } = 25;

    internal FfiAudioStreamBufferOptions ToNative()
    {
        if (RingMs is < 1 or > 10000) throw new ArgumentOutOfRangeException(nameof(RingMs));
        if (DecodeFrames is < 128 or > 16384) throw new ArgumentOutOfRangeException(nameof(DecodeFrames));
        if (RefillPercent is < 1 or > 100) throw new ArgumentOutOfRangeException(nameof(RefillPercent));
        if (PrebufferPercent > RefillPercent) throw new ArgumentOutOfRangeException(nameof(PrebufferPercent));
        return new FfiAudioStreamBufferOptions { RingMs = RingMs, DecodeFrames = DecodeFrames, RefillPercent = RefillPercent, PrebufferPercent = PrebufferPercent };
    }
}

public static partial class Audio
{
    /// <summary>Running decoders and external PCM writers retain their existing buffers.</summary>
    public static unsafe AudioStreamBufferOptions StreamBuffers
    {
        get
        {
            FfiAudioStreamBufferOptions value;
            AudioInterop.Check(NativeMethods.acacia_audio_get_stream_buffers((IntPtr)(&value)), "Stream buffer configuration read failed");
            return new AudioStreamBufferOptions { RingMs = value.RingMs, DecodeFrames = value.DecodeFrames, RefillPercent = value.RefillPercent, PrebufferPercent = value.PrebufferPercent };
        }
        set
        {
            FfiAudioStreamBufferOptions native = value.ToNative();
            AudioInterop.Check(NativeMethods.acacia_audio_set_stream_buffers((IntPtr)(&native)), "Stream buffer configuration change failed");
        }
    }
}
