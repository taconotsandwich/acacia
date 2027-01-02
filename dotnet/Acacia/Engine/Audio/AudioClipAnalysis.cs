namespace Acacia.Engine.Audio;

/// <summary>
/// Owned offline analysis at the clip's native rate, without a world or playback device.
/// Step bounds processing to a requested frame count; the object can be used on a worker.
/// Dispose releases the decoder and results. Snapshots use the original clip's source-frame clock.
/// </summary>
public sealed unsafe class AudioClipAnalysis : IDisposable
{
    private readonly ulong _handle;
    private int _disposed;

    public AudioClipAnalysis(AudioClipAsset clip, AudioClipAnalysisOptions? options = null)
    {
        ArgumentNullException.ThrowIfNull(clip);
        using AudioMemory memory = AudioMemory.FromRuntime();
        _handle = Create(clip, memory, options);
    }

    internal AudioClipAnalysis(AudioClipAsset clip, AudioMemory memory, AudioClipAnalysisOptions? options = null) =>
        _handle = Create(clip, memory, options);

    private static ulong Create(AudioClipAsset clip, AudioMemory memory, AudioClipAnalysisOptions? options)
    {
        ArgumentNullException.ThrowIfNull(clip);
        ArgumentNullException.ThrowIfNull(memory);
        var value = (options ?? new AudioClipAnalysisOptions()).ToNative();
        ulong handle;
        AudioInterop.Check(
            NativeMethods.acacia_audio_analysis_create(
                memory.RequireHandle(),
                clip.Handle,
                (IntPtr)(&value),
                (IntPtr)(&handle)
            ),
            "Clip analysis creation failed"
        );
        return handle;
    }

    private ulong RequireHandle()
    {
        ObjectDisposedException.ThrowIf(Volatile.Read(ref _disposed) != 0, this);
        return _handle;
    }

    public AudioClipAnalysisProgress Progress
    {
        get
        {
            FfiAudioClipAnalysisProgress value;
            AudioInterop.Check(
                NativeMethods.acacia_audio_analysis_get_progress(RequireHandle(), (IntPtr)(&value)),
                "Clip analysis progress read failed"
            );
            return AudioClipAnalysisProgress.FromNative(value);
        }
    }

    /// <summary>
    /// Decode at most 1..65536 frames, including seek preroll. Poll onset events between steps to avoid queue overflow.
    /// </summary>
    public AudioClipAnalysisProgress Step(int maxFrames = 1024)
    {
        AudioGuards.RequireParameter(maxFrames is >= 1 and <= 65536, "max_frames", "must be in 1..=65536");
        FfiAudioClipAnalysisProgress value;
        AudioInterop.Check(
            NativeMethods.acacia_audio_analysis_step(RequireHandle(), (uint)maxFrames, (IntPtr)(&value)),
            "Clip analysis step failed"
        );
        return AudioClipAnalysisProgress.FromNative(value);
    }

    public string? Error
    {
        get
        {
            ulong handle = RequireHandle();
            int length = NativeMethods.acacia_audio_analysis_get_error(handle, IntPtr.Zero, 0);
            if (length < 0)
                throw AudioException.Failure("Clip analysis error read failed");
            if (length == 0)
                return null;
            byte[] bytes = new byte[length];
            fixed (byte* buffer = bytes)
            {
                if (NativeMethods.acacia_audio_analysis_get_error(handle, (IntPtr)buffer, length) != length)
                    throw new InvalidOperationException("Clip analysis error changed while being read.");
            }
            return RuntimeReferenceGuards.GetUtf8String(bytes);
        }
    }

    public AudioLoudnessSnapshot? Loudness
    {
        get
        {
            FfiAudioLoudnessSnapshot value;
            return HasValue(NativeMethods.acacia_audio_analysis_get_loudness(RequireHandle(), (IntPtr)(&value)))
                ? AudioAnalysisRead.Loudness(value)
                : null;
        }
    }

    public AudioEnvelopeSnapshot? Envelope
    {
        get
        {
            FfiAudioEnvelopeSnapshot value;
            return HasValue(NativeMethods.acacia_audio_analysis_get_envelope(RequireHandle(), (IntPtr)(&value)))
                ? new AudioEnvelopeSnapshot(value.Level, (int)value.SampleRate, value.DspSample, value.Sequence)
                : null;
        }
    }

    public AudioOnsetSnapshot? Onset
    {
        get
        {
            FfiAudioOnsetSnapshot value;
            return HasValue(NativeMethods.acacia_audio_analysis_get_onset(RequireHandle(), (IntPtr)(&value)))
                ? new AudioOnsetSnapshot(
                    value.Flux,
                    value.Threshold,
                    value.Rms,
                    (int)value.SampleRate,
                    value.DspSample,
                    value.Sequence,
                    (long)value.OnsetCount,
                    value.LastOnsetSample,
                    value.DroppedEvents
                )
                : null;
        }
    }

    public AudioOnsetEvent? PollOnset()
    {
        FfiAudioOnsetEvent value;
        return HasValue(NativeMethods.acacia_audio_analysis_poll_onset(RequireHandle(), (IntPtr)(&value)))
            ? new AudioOnsetEvent(value.DspSample, value.Strength, (int)value.SampleRate)
            : null;
    }

    public bool ReadSpectrum(AudioSpectrumSnapshot snapshot) =>
        AudioAnalysisRead.ReadSpectrum(RequireHandle(), snapshot, NativeMethods.acacia_audio_analysis_read_spectrum);

    public bool ReadConstantQ(AudioConstantQSnapshot snapshot) =>
        AudioAnalysisRead.ReadConstantQ(RequireHandle(), snapshot, NativeMethods.acacia_audio_analysis_read_constant_q);

    public bool ReadLoudnessHistogram(AudioLoudnessHistogram histogram) =>
        AudioAnalysisRead.ReadLoudnessHistogram(
            RequireHandle(),
            histogram,
            NativeMethods.acacia_audio_analysis_read_loudness_histogram
        );

    private static bool HasValue(int status) =>
        status switch
        {
            0 => false,
            1 => true,
            _ => throw AudioException.Failure("Clip analysis result read failed"),
        };

    public void Dispose()
    {
        if (Interlocked.Exchange(ref _disposed, 1) == 0)
            AudioInterop.Check(NativeMethods.acacia_audio_analysis_release(_handle), "Clip analysis release failed");
    }
}
