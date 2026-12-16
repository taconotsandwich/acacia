using System.Numerics;

namespace Acacia.Engine;

public static unsafe partial class AudioMixer
{
    private const int MinSpectrumWindow = 128;
    private const int MaxSpectrumWindow = 16_384;

    /// <summary>Analyze post-fader mono-downmixed spectral flux with one hop of peak-picking lookahead.</summary>
    public static void StartOnset(AudioBusId bus, AudioOnsetOptions options)
    {
        if (
            options.WindowSize is < 128 or > 16384
            || !BitOperations.IsPow2(options.WindowSize)
            || options.HopSize < 1
            || options.HopSize > options.WindowSize
            || !float.IsFinite(options.Sensitivity)
            || options.Sensitivity is < 0f or > 100f
            || !float.IsFinite(options.HistoryMs)
            || options.HistoryMs is < 1f or > 10000f
            || !float.IsFinite(options.MinIntervalMs)
            || options.MinIntervalMs is < 0f or > 10000f
            || !float.IsFinite(options.SilenceDb)
            || options.SilenceDb is < -160f or > 0f
            || options.EventCapacity is < 1 or > 4096
        )
            throw new ArgumentOutOfRangeException(
                nameof(options),
                "Invalid onset window, threshold, timing, or queue capacity."
            );
        AudioInterop.Check(
            NativeMethods.acacia_audio_mixer_start_onset(
                bus.Value,
                (uint)options.WindowSize,
                (uint)options.HopSize,
                options.Sensitivity,
                options.HistoryMs,
                options.MinIntervalMs,
                options.SilenceDb,
                (uint)options.EventCapacity
            ),
            "Audio onset start failed"
        );
    }

    public static void StopOnset(AudioBusId bus) =>
        AudioInterop.Check(NativeMethods.acacia_audio_mixer_stop_onset(bus.Value), "Audio onset stop failed");

    public static void ResetOnset(AudioBusId bus) =>
        AudioInterop.Check(NativeMethods.acacia_audio_mixer_reset_onset(bus.Value), "Audio onset reset failed");

    public static bool IsOnsetRunning(AudioBusId bus) =>
        AudioInterop.ReadBool(
            NativeMethods.acacia_audio_mixer_is_onset_running(bus.Value),
            "Audio onset state read failed"
        );

    public static AudioOnsetSnapshot? Onset(AudioBusId bus)
    {
        FfiAudioOnsetSnapshot value;
        int status = NativeMethods.acacia_audio_mixer_get_onset(bus.Value, (IntPtr)(&value));
        if (status < 0)
            throw new InvalidOperationException(NativeErrors.Describe("Audio onset read failed"));
        return status == 0
            ? null
            : new AudioOnsetSnapshot(
                value.Flux,
                value.Threshold,
                value.Rms,
                value.SampleRate,
                value.DspSample,
                value.Sequence,
                value.OnsetCount,
                value.LastOnsetSample,
                value.DroppedEvents
            );
    }

    /// <summary>Consume the oldest queued onset. Multiple readers share this queue.</summary>
    public static AudioOnsetEvent? PollOnset(AudioBusId bus)
    {
        FfiAudioOnsetEvent value;
        int status = NativeMethods.acacia_audio_mixer_poll_onset(bus.Value, (IntPtr)(&value));
        if (status < 0)
            throw new InvalidOperationException(NativeErrors.Describe("Audio onset event read failed"));
        return status == 0 ? null : new AudioOnsetEvent(value.DspSample, value.Strength, value.SampleRate);
    }

    public static void StartEnvelope(AudioBusId bus, AudioEnvelopeOptions options)
    {
        if (
            !float.IsFinite(options.AttackMs)
            || options.AttackMs is < 0f or > 60000f
            || !float.IsFinite(options.ReleaseMs)
            || options.ReleaseMs is < 0f or > 60000f
            || options.HopSize is < 1 or > 65536
        )
            throw new ArgumentOutOfRangeException(
                nameof(options),
                "Envelope times must be in 0..60000 ms and hop size in 1..65536."
            );
        EnumGuards.ThrowIfUndefined(options.Mode, nameof(options));
        AudioInterop.Check(
            NativeMethods.acacia_audio_mixer_start_envelope(
                bus.Value,
                options.AttackMs,
                options.ReleaseMs,
                (uint)options.HopSize,
                (byte)options.Mode
            ),
            "Audio envelope start failed"
        );
    }

    public static void StopEnvelope(AudioBusId bus) =>
        AudioInterop.Check(NativeMethods.acacia_audio_mixer_stop_envelope(bus.Value), "Audio envelope stop failed");

    public static void ResetEnvelope(AudioBusId bus) =>
        AudioInterop.Check(NativeMethods.acacia_audio_mixer_reset_envelope(bus.Value), "Audio envelope reset failed");

    public static bool IsEnvelopeRunning(AudioBusId bus) =>
        AudioInterop.ReadBool(
            NativeMethods.acacia_audio_mixer_is_envelope_running(bus.Value),
            "Audio envelope state read failed"
        );

    public static AudioEnvelopeSnapshot? Envelope(AudioBusId bus)
    {
        FfiAudioEnvelopeSnapshot value;
        int status = NativeMethods.acacia_audio_mixer_get_envelope(bus.Value, (IntPtr)(&value));
        if (status < 0)
            throw new InvalidOperationException(NativeErrors.Describe("Audio envelope read failed"));
        return status == 0
            ? null
            : new AudioEnvelopeSnapshot(value.Level, value.SampleRate, value.DspSample, value.Sequence);
    }

    /// <summary>Start post-fader constant-Q analysis. Kernels are prepared before installation.</summary>
    public static void StartConstantQ(AudioBusId bus, AudioConstantQOptions options)
    {
        if (
            !float.IsFinite(options.MinHz)
            || options.MinHz <= 0f
            || options.Bands is < 1 or > 256
            || options.BandsPerOctave is < 1 or > 96
            || options.HopSize is < 1 or > 65536
        )
            throw new ArgumentOutOfRangeException(
                nameof(options),
                "Invalid constant-Q frequencies, band count, or hop size."
            );
        EnumGuards.ThrowIfUndefined(options.Window, nameof(options));
        AudioInterop.Check(
            NativeMethods.acacia_audio_mixer_start_constant_q(
                bus.Value,
                options.MinHz,
                (uint)options.Bands,
                (uint)options.BandsPerOctave,
                (uint)options.HopSize,
                (byte)options.Window
            ),
            "Audio constant-Q start failed"
        );
    }

    public static void StopConstantQ(AudioBusId bus) =>
        AudioInterop.Check(NativeMethods.acacia_audio_mixer_stop_constant_q(bus.Value), "Audio constant-Q stop failed");

    public static bool IsConstantQRunning(AudioBusId bus) =>
        AudioInterop.ReadBool(
            NativeMethods.acacia_audio_mixer_is_constant_q_running(bus.Value),
            "Audio constant-Q state read failed"
        );

    public static AudioConstantQSnapshot? ConstantQ(AudioBusId bus)
    {
        var snapshot = new AudioConstantQSnapshot();
        return ReadConstantQ(bus, snapshot) ? snapshot : null;
    }

    /// <summary>Reuse snapshot buffers without allocation after the first read.</summary>
    public static bool ReadConstantQ(AudioBusId bus, AudioConstantQSnapshot snapshot) =>
        AudioAnalysisRead.ReadConstantQ(bus.Value, snapshot, static (id, header, magnitudes, phases, capacity) =>
            NativeMethods.acacia_audio_mixer_read_constant_q(checked((uint)id), header, magnitudes, phases, capacity)
        );

    /// <summary>
    /// Start analyzing the bus's post-fader output; a tap already running on the bus is replaced. The first snapshot
    /// arrives once a whole hop has been rendered. A build with the <c>audio_analysis</c> knob off throws.
    /// </summary>
    public static void StartSpectrum(AudioBusId bus, AudioSpectrumOptions options)
    {
        if (
            options.WindowSize is < MinSpectrumWindow or > MaxSpectrumWindow
            || !BitOperations.IsPow2(options.WindowSize)
        )
            throw new ArgumentOutOfRangeException(
                $"{nameof(options)}.{nameof(AudioSpectrumOptions.WindowSize)}",
                options.WindowSize,
                "WindowSize must be a power of two in 128..16384."
            );
        EnumGuards.ThrowIfUndefined(options.Window, $"{nameof(options)}.{nameof(AudioSpectrumOptions.Window)}");
        if (options.HopSize < 0 || options.HopSize > options.WindowSize)
            throw new ArgumentOutOfRangeException(
                $"{nameof(options)}.{nameof(AudioSpectrumOptions.HopSize)}",
                options.HopSize,
                "HopSize must be between 0 and WindowSize."
            );
        if (!float.IsFinite(options.MinHz) || options.MinHz < 0f)
            throw new ArgumentOutOfRangeException(nameof(options), "MinHz must be finite and non-negative.");
        if (options.MaxHz is float maxHz && (!float.IsFinite(maxHz) || maxHz < options.MinHz))
            throw new ArgumentOutOfRangeException(nameof(options), "MaxHz must be finite and at least MinHz.");

        AudioInterop.Check(
            NativeMethods.acacia_audio_mixer_start_spectrum(
                bus.Value,
                (uint)options.WindowSize,
                (byte)options.Window,
                (uint)options.HopSize,
                options.MinHz,
                options.MaxHz ?? -1f
            ),
            "Audio spectrum start failed"
        );
    }

    /// <summary>Stop the bus's spectrum tap. A bus without one is left alone.</summary>
    public static void StopSpectrum(AudioBusId bus) =>
        AudioInterop.Check(NativeMethods.acacia_audio_mixer_stop_spectrum(bus.Value), "Audio spectrum stop failed");

    /// <summary>Whether a spectrum tap runs on the bus.</summary>
    public static bool IsSpectrumRunning(AudioBusId bus) =>
        AudioInterop.ReadBool(
            NativeMethods.acacia_audio_mixer_is_spectrum_running(bus.Value),
            "Audio spectrum state read failed"
        );

    /// <summary>
    /// The newest analysis of the bus, or null while no tap runs or none has completed a hop yet. This allocates the
    /// bins;
    /// <see cref="ReadSpectrum"/> fills a snapshot the caller keeps.
    /// </summary>
    public static AudioSpectrumSnapshot? Spectrum(AudioBusId bus)
    {
        var snapshot = new AudioSpectrumSnapshot();
        return ReadSpectrum(bus, snapshot) ? snapshot : null;
    }

    /// <summary>
    /// Fill <paramref name="snapshot"/> with the newest analysis of the bus, without allocating when the snapshot was
    /// sized
    /// by an earlier read. False means no new reading: no tap runs, none has completed a hop yet, or the render thread
    /// kept
    /// overtaking the read.
    /// </summary>
    public static bool ReadSpectrum(AudioBusId bus, AudioSpectrumSnapshot snapshot) =>
        AudioAnalysisRead.ReadSpectrum(bus.Value, snapshot, static (id, header, magnitudes, phases, capacity) =>
            NativeMethods.acacia_audio_mixer_read_spectrum(checked((uint)id), header, magnitudes, phases, capacity)
        );

    /// <summary>
    /// Start measuring the bus's post-fader loudness and true peak; a tap already running on the bus starts over. The
    /// first
    /// reading arrives after 100 ms of audio, the momentary loudness after 400 ms and the short-term loudness after 3
    /// s.
    /// </summary>
    public static void StartLoudness(AudioBusId bus) =>
        AudioInterop.Check(NativeMethods.acacia_audio_mixer_start_loudness(bus.Value), "Audio loudness start failed");

    /// <summary>Stop the bus's loudness tap. A bus without one is left alone.</summary>
    public static void StopLoudness(AudioBusId bus) =>
        AudioInterop.Check(NativeMethods.acacia_audio_mixer_stop_loudness(bus.Value), "Audio loudness stop failed");

    /// <summary>Whether a loudness tap runs on the bus.</summary>
    public static bool IsLoudnessRunning(AudioBusId bus) =>
        AudioInterop.ReadBool(
            NativeMethods.acacia_audio_mixer_is_loudness_running(bus.Value),
            "Audio loudness state read failed"
        );

    /// <summary>
    /// Start the bus's measurement over: the integrated loudness, the maxima and the true peak forget what they heard.
    /// A bus
    /// without a tap is left alone.
    /// </summary>
    public static void ResetLoudness(AudioBusId bus) =>
        AudioInterop.Check(NativeMethods.acacia_audio_mixer_reset_loudness(bus.Value), "Audio loudness reset failed");

    /// <summary>The newest reading of the bus, or null while no tap runs or none has completed a block yet.</summary>
    public static AudioLoudnessSnapshot? Loudness(AudioBusId bus)
    {
        FfiAudioLoudnessSnapshot value;
        int status = NativeMethods.acacia_audio_mixer_get_loudness(bus.Value, (IntPtr)(&value));
        if (status < 0)
            throw new InvalidOperationException(NativeErrors.Describe("Audio loudness read failed"));
        if (status == 0)
            return null;
        return AudioAnalysisRead.Loudness(value);
    }

    public static AudioLoudnessHistogram? LoudnessHistogram(AudioBusId bus)
    {
        var histogram = new AudioLoudnessHistogram();
        return ReadLoudnessHistogram(bus, histogram) ? histogram : null;
    }

    /// <summary>Reuse the counts buffer; the snapshot and histogram come from the same publication.</summary>
    public static bool ReadLoudnessHistogram(AudioBusId bus, AudioLoudnessHistogram histogram) =>
        AudioAnalysisRead.ReadLoudnessHistogram(bus.Value, histogram, static (id, header, counts, capacity) =>
            NativeMethods.acacia_audio_mixer_read_loudness_histogram(checked((uint)id), header, counts, capacity)
        );
}
