namespace Acacia.Engine.Audio;

public static partial class Audio
{
    /// <summary>
    /// Keep the first block of a streamed clip decoded, so its voices start without waiting for the decoder. Dispose
    /// the result to give the block back.
    /// </summary>
    public static unsafe AudioStreamPrefetch PrefetchStream(AudioClipAsset clip)
    {
        ArgumentNullException.ThrowIfNull(clip);
        ulong handle;
        AudioInterop.Check(
            NativeMethods.acacia_audio_stream_prefetch_create(clip.Handle, (IntPtr)(&handle)),
            "Stream prefetch failed"
        );
        return new(handle);
    }

    /// <summary>Read aggregate encoded buffering without retaining decoders or audio buffers.</summary>
    public static unsafe AudioStreamBufferStatus StreamBufferStatus
    {
        get
        {
            FfiAudioStreamBufferStatus value;
            AudioInterop.Check(
                NativeMethods.acacia_audio_get_stream_buffer_status((IntPtr)(&value)),
                "Stream buffer status read failed"
            );
            return new(
                (int)value.ActiveDecoders,
                (int)value.PendingDecoders,
                value.BufferedFrames,
                value.CapacityFrames,
                value.RequestedCapacityFrames,
                (long)value.RefillCount,
                value.DecodedFrames
            );
        }
    }

    /// <summary>
    /// Prepares live changes before admission. Unread PCM survives; shrinking may wait for consumption. External PCM
    /// writers are independent.
    /// </summary>
    public static unsafe AudioStreamBufferOptions StreamBuffers
    {
        get
        {
            FfiAudioStreamBufferOptions value;
            AudioInterop.Check(
                NativeMethods.acacia_audio_get_stream_buffers((IntPtr)(&value)),
                "Stream buffer configuration read failed"
            );
            return new AudioStreamBufferOptions
            {
                RingMs = (int)value.RingMs,
                DecodeFrames = (int)value.DecodeFrames,
                ReadChunkBytes = (int)value.ReadChunkBytes,
                RefillPercent = (int)value.RefillPercent,
                PrebufferPercent = (int)value.PrebufferPercent,
            };
        }
        set
        {
            FfiAudioStreamBufferOptions native = value.ToNative();
            AudioInterop.Check(
                NativeMethods.acacia_audio_set_stream_buffers((IntPtr)(&native)),
                "Stream buffer configuration change failed"
            );
        }
    }
}
