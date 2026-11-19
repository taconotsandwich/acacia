namespace Acacia.Engine;

public enum AudioClipAnalysisState : byte { Ready, Running, Finished, Failed }

public readonly record struct AudioClipAnalysisProgress(ulong ProcessedFrames, ulong? TotalFrames,
    uint SampleRate, ushort Channels, AudioClipAnalysisState State, float Peak, float Rms, ulong StartFrame)
{
    internal static AudioClipAnalysisProgress FromNative(FfiAudioClipAnalysisProgress value) =>
        new(value.ProcessedFrames, value.TotalKnown != 0 ? value.TotalFrames : null, value.SampleRate,
            value.Channels, (AudioClipAnalysisState)value.State, value.Peak, value.Rms, value.StartFrame);
}

public sealed record AudioClipAnalysisOptions
{
    public ulong StartFrame { get; init; }
    public ulong? EndFrame { get; init; }
    public bool Loudness { get; init; } = true;
    public AudioEnvelopeOptions? Envelope { get; init; }
    public AudioSpectrumOptions? Spectrum { get; init; }
    public AudioConstantQOptions? ConstantQ { get; init; }
    public AudioOnsetOptions? Onset { get; init; }

    private static uint Unsigned(int value, string name)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(value, name);
        return (uint)value;
    }

    internal FfiAudioClipAnalysisOptions ToNative()
    {
        if (EndFrame is ulong end && end < StartFrame)
            throw new ArgumentOutOfRangeException(nameof(EndFrame), "EndFrame must be at least StartFrame.");
        FfiAudioClipAnalysisOptions value = new() {
            Flags = (Loudness ? 1u : 0u) | (EndFrame.HasValue ? 32u : 0u),
            StartFrame = StartFrame,
            EndFrame = EndFrame ?? 0,
        };
        if (Envelope is { } envelope)
        {
            value.Flags |= 2;
            value.EnvelopeAttackMs = envelope.AttackMs;
            value.EnvelopeReleaseMs = envelope.ReleaseMs;
            value.EnvelopeHopSize = Unsigned(envelope.HopSize, nameof(envelope.HopSize));
            value.EnvelopeMode = (uint)envelope.Mode;
        }
        if (Spectrum is { } spectrum)
        {
            if (spectrum.MaxHz is float maximum && (!float.IsFinite(maximum) || maximum < spectrum.MinHz))
                throw new ArgumentOutOfRangeException(nameof(Spectrum), "MaxHz must be finite and at least MinHz.");
            value.Flags |= 4;
            value.SpectrumWindowSize = Unsigned(spectrum.WindowSize, nameof(spectrum.WindowSize));
            value.SpectrumHopSize = Unsigned(spectrum.HopSize, nameof(spectrum.HopSize));
            value.SpectrumWindow = (uint)spectrum.Window;
            value.SpectrumMinHz = spectrum.MinHz;
            value.SpectrumMaxHz = spectrum.MaxHz ?? -1f;
        }
        if (ConstantQ is { } constantQ)
        {
            value.Flags |= 8;
            value.ConstantQMinHz = constantQ.MinHz;
            value.ConstantQBands = Unsigned(constantQ.Bands, nameof(constantQ.Bands));
            value.ConstantQBandsPerOctave = Unsigned(constantQ.BandsPerOctave, nameof(constantQ.BandsPerOctave));
            value.ConstantQHopSize = Unsigned(constantQ.HopSize, nameof(constantQ.HopSize));
            value.ConstantQWindow = (uint)constantQ.Window;
        }
        if (Onset is { } onset)
        {
            value.Flags |= 16;
            value.OnsetWindowSize = Unsigned(onset.WindowSize, nameof(onset.WindowSize));
            value.OnsetHopSize = Unsigned(onset.HopSize, nameof(onset.HopSize));
            value.OnsetSensitivity = onset.Sensitivity;
            value.OnsetHistoryMs = onset.HistoryMs;
            value.OnsetMinIntervalMs = onset.MinIntervalMs;
            value.OnsetSilenceDb = onset.SilenceDb;
            value.OnsetEventCapacity = Unsigned(onset.EventCapacity, nameof(onset.EventCapacity));
        }
        return value;
    }
}

/// <summary>
/// Owned offline analysis at the clip's native rate, without a world or playback device.
/// Step bounds processing to a requested frame count; the object can be used on a worker.
/// Dispose releases the decoder and results. Snapshots use the original clip's source-frame clock.
/// </summary>
public sealed unsafe class AudioClipAnalysis : IDisposable
{
    private readonly ulong _handle;
    private int _disposed;
    private AudioClipAnalysis(ulong handle) => _handle = handle;

    public static AudioClipAnalysis Create(AudioClipAsset clip, AudioMemory memory, AudioClipAnalysisOptions? options = null)
    {
        ArgumentNullException.ThrowIfNull(clip);
        ArgumentNullException.ThrowIfNull(memory);
        var value = (options ?? new AudioClipAnalysisOptions()).ToNative();
        ulong handle;
        AudioInterop.Check(NativeMethods.acacia_audio_analysis_create(memory.RequireHandle(), clip.Handle, (IntPtr)(&value), (IntPtr)(&handle)), "Clip analysis creation failed");
        return new AudioClipAnalysis(handle);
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
            AudioInterop.Check(NativeMethods.acacia_audio_analysis_get_progress(RequireHandle(), (IntPtr)(&value)), "Clip analysis progress read failed");
            return AudioClipAnalysisProgress.FromNative(value);
        }
    }

    /// <summary>Decode at most 1..65536 frames, including seek preroll. Poll onset events between steps to avoid queue overflow.</summary>
    public AudioClipAnalysisProgress Step(int maxFrames = 1024)
    {
        if (maxFrames is < 1 or > 65536) throw new ArgumentOutOfRangeException(nameof(maxFrames));
        FfiAudioClipAnalysisProgress value;
        AudioInterop.Check(NativeMethods.acacia_audio_analysis_step(RequireHandle(), (uint)maxFrames, (IntPtr)(&value)), "Clip analysis step failed");
        return AudioClipAnalysisProgress.FromNative(value);
    }

    public string? Error
    {
        get
        {
            ulong handle = RequireHandle();
            int length = NativeMethods.acacia_audio_analysis_get_error(handle, IntPtr.Zero, 0);
            if (length < 0) throw new InvalidOperationException(NativeErrors.Describe("Clip analysis error read failed"));
            if (length == 0) return null;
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
                ? AudioAnalysisRead.Loudness(value) : null;
        }
    }

    public AudioEnvelopeSnapshot? Envelope
    {
        get
        {
            FfiAudioEnvelopeSnapshot value;
            return HasValue(NativeMethods.acacia_audio_analysis_get_envelope(RequireHandle(), (IntPtr)(&value)))
                ? new AudioEnvelopeSnapshot(value.Level, value.SampleRate, value.DspSample, value.Sequence) : null;
        }
    }

    public AudioOnsetSnapshot? Onset
    {
        get
        {
            FfiAudioOnsetSnapshot value;
            return HasValue(NativeMethods.acacia_audio_analysis_get_onset(RequireHandle(), (IntPtr)(&value)))
                ? new AudioOnsetSnapshot(value.Flux, value.Threshold, value.Rms, value.SampleRate, value.DspSample,
                    value.Sequence, value.OnsetCount, value.LastOnsetSample, value.DroppedEvents) : null;
        }
    }

    public AudioOnsetEvent? PollOnset()
    {
        FfiAudioOnsetEvent value;
        return HasValue(NativeMethods.acacia_audio_analysis_poll_onset(RequireHandle(), (IntPtr)(&value)))
            ? new AudioOnsetEvent(value.DspSample, value.Strength, value.SampleRate) : null;
    }

    public bool ReadSpectrum(AudioSpectrumSnapshot snapshot) =>
        AudioAnalysisRead.ReadSpectrum(RequireHandle(), snapshot, NativeMethods.acacia_audio_analysis_read_spectrum);

    public bool ReadConstantQ(AudioConstantQSnapshot snapshot) =>
        AudioAnalysisRead.ReadConstantQ(RequireHandle(), snapshot, NativeMethods.acacia_audio_analysis_read_constant_q);

    public bool ReadLoudnessHistogram(AudioLoudnessHistogram histogram) =>
        AudioAnalysisRead.ReadLoudnessHistogram(RequireHandle(), histogram, NativeMethods.acacia_audio_analysis_read_loudness_histogram);

    private static bool HasValue(int status) => status switch
    {
        0 => false,
        1 => true,
        _ => throw new InvalidOperationException(NativeErrors.Describe("Clip analysis result read failed")),
    };

    public void Dispose()
    {
        if (Interlocked.Exchange(ref _disposed, 1) == 0)
            AudioInterop.Check(NativeMethods.acacia_audio_analysis_release(_handle), "Clip analysis release failed");
    }
}
