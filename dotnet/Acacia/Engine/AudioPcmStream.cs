namespace Acacia.Engine;

public readonly record struct AudioPcmStreamOptions
{
    public AudioConcurrencyOptions? Concurrency { get; init; }
    public AudioAmbisonicOptions? Ambisonic { get; init; }
    public AudioPcmStreamOptions() { }
    public uint SampleRate { get; init; } = 48_000;
    public ushort Channels { get; init; } = 2;
    /// <summary>Ring capacity in milliseconds; playback starts at quarter-full or Finish.</summary>
    public uint LatencyMs { get; init; } = 120;
    public AudioBusId Bus { get; init; } = AudioBusId.Master;
    public float Volume { get; init; } = 1f;
    public byte Priority { get; init; } = 128;
    public AudioFade FadeIn { get; init; } = AudioFade.Immediate;

    internal FfiAudioPcmStreamOptions ToNative()
    {
        if (SampleRate == 0) throw new ArgumentOutOfRangeException(nameof(SampleRate));
        if (Channels is 0 or > 64) throw new ArgumentOutOfRangeException(nameof(Channels));
        if (Ambisonic is { } soundfield)
        {
            _ = soundfield.ToNative();
            if (Channels != 4) throw new ArgumentException("Ambisonic PCM requires four channels.", nameof(Channels));
        }
        if (LatencyMs == 0) throw new ArgumentOutOfRangeException(nameof(LatencyMs));
        ulong frames = ((ulong)SampleRate * LatencyMs + 999) / 1000;
        if (frames > 1_048_576ul / Channels)
            throw new ArgumentOutOfRangeException(nameof(LatencyMs), "PCM ring may hold at most 1048576 interleaved samples.");
        AudioGuards.RequireNonNegative(Volume, nameof(Volume));
        AudioGuards.RequireFade(FadeIn, nameof(FadeIn));
        return new FfiAudioPcmStreamOptions {
            SampleRate = SampleRate, Channels = Channels, LatencyMs = LatencyMs,
            Bus = Bus.Value, Volume = Volume, Priority = Priority,
            FadeInSeconds = FadeIn.Seconds, FadeShape = (byte)FadeIn.Shape,
        };
    }
}

public readonly record struct AudioStreamCursor(ulong Generation, ulong ConsumedFrames);
public readonly record struct AudioPcmStreamStatus(
    ulong CapacityFrames, ulong BufferedFrames, ulong WritableFrames, ulong UnderrunFrames,
    ulong Generation, AudioStreamCursor? Cursor, bool Finished, bool VoiceFinished);

/// <summary>A bounded PCM writer feeding a normal mixer voice. Dispose finishes the writer and lets queued audio drain.</summary>
public sealed unsafe class AudioPcmStream : IDisposable
{
    private readonly ulong _handle;
    private int _disposed;
    public AudioVoice Voice { get; }
    public AudioPcmFormat Format { get; }
    public AudioVoiceMonitor GetMonitor() => Voice.GetMonitor();

    internal AudioPcmStream(ulong handle, uint voice, AudioPcmStreamOptions options)
    {
        if (handle == 0) throw new ArgumentException("PCM stream handle must not be zero", nameof(handle));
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
            AudioInterop.Check(NativeMethods.acacia_audio_pcm_stream_get_status(RequireHandle(), (IntPtr)(&value)), "PCM stream status failed");
            AudioStreamCursor? cursor = (value.Flags & 4) != 0 ? new(value.CursorGeneration, value.ConsumedFrames) : null;
            return new(value.CapacityFrames, value.BufferedFrames, value.WritableFrames, value.UnderrunFrames,
                value.Generation, cursor, (value.Flags & 1) != 0, (value.Flags & 2) != 0);
        }
    }

    /// <summary>Write complete interleaved frames that fit. Returns frames accepted; an incomplete trailing frame is ignored.</summary>
    public int WriteInterleaved(ReadOnlySpan<float> samples)
    {
        fixed (float* pointer = samples)
        {
            uint written;
            AudioInterop.Check(NativeMethods.acacia_audio_pcm_stream_write(RequireHandle(), (IntPtr)pointer, samples.Length, (IntPtr)(&written)), "PCM stream write failed");
            return checked((int)written);
        }
    }

    /// <summary>Preserve unread PCM while resizing. Returns false while a prior resize is pending or unread frames do not fit.</summary>
    public bool TryResizeBuffer(uint capacityFrames)
    {
        if (capacityFrames == 0 || capacityFrames > 1_048_576u / Format.Channels)
            throw new ArgumentOutOfRangeException(nameof(capacityFrames));
        byte resized;
        AudioInterop.Check(NativeMethods.acacia_audio_pcm_stream_try_resize_buffer(RequireHandle(), capacityFrames, (IntPtr)(&resized)), "PCM stream resize failed");
        return resized != 0;
    }

    /// <summary>Discard queued PCM and begin a fresh generation. Finished streams cannot restart.</summary>
    public ulong Flush()
    {
        ulong generation;
        AudioInterop.Check(NativeMethods.acacia_audio_pcm_stream_flush(RequireHandle(), (IntPtr)(&generation)), "PCM stream flush failed");
        return generation;
    }

    public void Finish() => AudioInterop.Check(NativeMethods.acacia_audio_pcm_stream_finish(RequireHandle()), "PCM stream finish failed");

    public void Dispose()
    {
        if (Interlocked.Exchange(ref _disposed, 1) == 0)
            AudioInterop.Check(NativeMethods.acacia_audio_pcm_stream_release(_handle), "PCM stream release failed");
    }
}

public static partial class Audio
{
    public static unsafe AudioPcmStream PlayPcmStream(AudioPcmStreamOptions? options = null)
    {
        AudioPcmStreamOptions resolved = options ?? new AudioPcmStreamOptions();
        FfiAudioPcmStreamOptions native = resolved.ToNative();
        using var concurrency = new AudioConcurrencyPins(resolved.Concurrency);
        using var ambisonic = new AudioAmbisonicPins(resolved.Ambisonic);
        ulong handle;
        uint voice;
        AudioInterop.Check(NativeMethods.acacia_audio_pcm_stream_open((IntPtr)(&native), concurrency.Pointer, ambisonic.Pointer, (IntPtr)(&handle), (IntPtr)(&voice)), "PCM stream creation failed");
        return new AudioPcmStream(handle, voice, resolved);
    }
}
