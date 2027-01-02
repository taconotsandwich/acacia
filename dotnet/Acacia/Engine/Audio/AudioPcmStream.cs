namespace Acacia.Engine.Audio;

/// <summary>
/// A bounded PCM writer feeding a normal mixer voice. Dispose finishes the writer and lets queued audio drain.
/// </summary>
public sealed unsafe class AudioPcmStream : IDisposable
{
    private readonly ulong _handle;
    private int _disposed;
    public AudioVoice Voice { get; }
    public AudioPcmFormat Format { get; }

    internal AudioVoiceMonitor GetMonitor() => Voice.GetMonitor();

    internal AudioPcmStream(ulong handle, uint voice, AudioPcmStreamOptions options)
    {
        if (handle == 0)
            throw new ArgumentException("PCM stream handle must not be zero", nameof(handle));
        _handle = handle;
        Voice = new AudioVoice(voice);
        Format = new AudioPcmFormat(options.SampleRate, options.Channels);
    }

    private ulong RequireHandle()
    {
        ObjectDisposedException.ThrowIf(Volatile.Read(ref _disposed) != 0, this);
        return _handle;
    }

    public AudioPcmStreamStatus Status
    {
        get
        {
            FfiAudioPcmStreamStatus value;
            AudioInterop.Check(
                NativeMethods.acacia_audio_pcm_stream_get_status(RequireHandle(), (IntPtr)(&value)),
                "PCM stream status failed"
            );
            AudioStreamCursor? cursor =
                (value.Flags & 4) != 0 ? new(value.CursorGeneration, value.ConsumedFrames) : null;
            return new(
                value.CapacityFrames,
                value.BufferedFrames,
                value.WritableFrames,
                value.UnderrunFrames,
                value.Generation,
                cursor,
                (value.Flags & 1) != 0,
                (value.Flags & 2) != 0
            );
        }
    }

    /// <summary>
    /// Write complete interleaved frames that fit. Returns frames accepted; an incomplete trailing frame is ignored.
    /// </summary>
    public int WriteInterleaved(ReadOnlySpan<float> samples)
    {
        fixed (float* pointer = samples)
        {
            uint written;
            AudioInterop.Check(
                NativeMethods.acacia_audio_pcm_stream_write(
                    RequireHandle(),
                    (IntPtr)pointer,
                    samples.Length,
                    (IntPtr)(&written)
                ),
                "PCM stream write failed"
            );
            return checked((int)written);
        }
    }

    /// <summary>
    /// Preserve unread PCM while resizing. Returns false while a prior resize is pending or unread frames do not fit.
    /// </summary>
    public bool TryResizeBuffer(int capacityFrames)
    {
        AudioGuards.RequireParameter(
            capacityFrames >= 1 && capacityFrames <= 1_048_576 / Format.Channels,
            "capacity_frames",
            "requires 1..=1048576 buffered samples"
        );
        byte resized;
        AudioInterop.Check(
            NativeMethods.acacia_audio_pcm_stream_try_resize_buffer(
                RequireHandle(),
                (uint)capacityFrames,
                (IntPtr)(&resized)
            ),
            "PCM stream resize failed"
        );
        return resized != 0;
    }

    /// <summary>Discard queued PCM and begin a fresh generation. Finished streams cannot restart.</summary>
    public ulong Flush()
    {
        ulong generation;
        AudioInterop.Check(
            NativeMethods.acacia_audio_pcm_stream_flush(RequireHandle(), (IntPtr)(&generation)),
            "PCM stream flush failed"
        );
        return generation;
    }

    public void Finish() =>
        AudioInterop.Check(NativeMethods.acacia_audio_pcm_stream_finish(RequireHandle()), "PCM stream finish failed");

    public void Dispose()
    {
        if (Interlocked.Exchange(ref _disposed, 1) == 0)
            AudioInterop.Check(NativeMethods.acacia_audio_pcm_stream_release(_handle), "PCM stream release failed");
    }
}
