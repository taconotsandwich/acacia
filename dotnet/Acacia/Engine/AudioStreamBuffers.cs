namespace Acacia.Engine;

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
        if (RingMs is < 1 or > 10000) throw new ArgumentOutOfRangeException(nameof(RingMs));
        if (DecodeFrames is < 128 or > 16384) throw new ArgumentOutOfRangeException(nameof(DecodeFrames));
        if (ReadChunkBytes is < 256 or > 1048576) throw new ArgumentOutOfRangeException(nameof(ReadChunkBytes));
        if (RefillPercent is < 1 or > 100) throw new ArgumentOutOfRangeException(nameof(RefillPercent));
        if (PrebufferPercent > RefillPercent) throw new ArgumentOutOfRangeException(nameof(PrebufferPercent));
        return new FfiAudioStreamBufferOptions { RingMs = RingMs, DecodeFrames = DecodeFrames, ReadChunkBytes = ReadChunkBytes, RefillPercent = RefillPercent, PrebufferPercent = PrebufferPercent };
    }
}

/// <summary>Encoded clip buffering at the latest worker round. Capacities sum source frames across decoders.</summary>
public readonly record struct AudioStreamBufferStatus(
    uint ActiveDecoders, uint PendingDecoders, ulong BufferedFrames,
    ulong CapacityFrames, ulong RequestedCapacityFrames, ulong RefillCount, ulong DecodedFrames);

public static partial class Audio
{
    /// <summary>Read aggregate encoded buffering without retaining decoders or audio buffers.</summary>
    public static unsafe AudioStreamBufferStatus StreamBufferStatus
    {
        get
        {
            FfiAudioStreamBufferStatus value;
            AudioInterop.Check(NativeMethods.acacia_audio_get_stream_buffer_status((IntPtr)(&value)), "Stream buffer status read failed");
            return new(value.ActiveDecoders, value.PendingDecoders, value.BufferedFrames,
                value.CapacityFrames, value.RequestedCapacityFrames, value.RefillCount, value.DecodedFrames);
        }
    }

    /// <summary>Prepares live changes before admission. Unread PCM survives; shrinking may wait for consumption. External PCM writers are independent.</summary>
    public static unsafe AudioStreamBufferOptions StreamBuffers
    {
        get
        {
            FfiAudioStreamBufferOptions value;
            AudioInterop.Check(NativeMethods.acacia_audio_get_stream_buffers((IntPtr)(&value)), "Stream buffer configuration read failed");
            return new AudioStreamBufferOptions { RingMs = value.RingMs, DecodeFrames = value.DecodeFrames, ReadChunkBytes = value.ReadChunkBytes, RefillPercent = value.RefillPercent, PrebufferPercent = value.PrebufferPercent };
        }
        set
        {
            FfiAudioStreamBufferOptions native = value.ToNative();
            AudioInterop.Check(NativeMethods.acacia_audio_set_stream_buffers((IntPtr)(&native)), "Stream buffer configuration change failed");
        }
    }
}
