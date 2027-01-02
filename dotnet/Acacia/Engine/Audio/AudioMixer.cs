using System.Numerics;

namespace Acacia.Engine.Audio;

/// <summary>Typed access to audio mixer buses.</summary>
public static unsafe partial class AudioMixer
{
    /// <summary>Reset all bus and bus-effect costs without changing signal meters or DSP state.</summary>
    internal static void ResetCosts() =>
        AudioInterop.Check(NativeMethods.acacia_audio_mixer_reset_costs(), "Audio mixer cost reset failed");

    /// <summary>Align audio routes to a fixed total DSP delay. Zero disables compensation.</summary>
    public static void SetLatencyCompensation(int frames)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(frames);
        AudioInterop.Check(
            NativeMethods.acacia_audio_mixer_set_latency_compensation((uint)frames),
            "Audio latency compensation setup failed"
        );
    }

    internal static unsafe AudioLatencyCompensationStatus LatencyCompensation
    {
        get
        {
            FfiAudioLatencyCompensationStatus status;
            AudioInterop.Check(
                NativeMethods.acacia_audio_mixer_get_latency_compensation((IntPtr)(&status)),
                "Audio latency compensation query failed"
            );
            return new((AudioLatencyCompensationState)status.State, status.BudgetFrames, status.RequiredFrames);
        }
    }

    /// <summary>The root master bus.</summary>
    public static AudioBus MasterBus => GetBus(AudioBusId.Master);

    /// <summary>The default music bus.</summary>
    public static AudioBus MusicBus => GetBus(AudioBusId.Music);

    /// <summary>The default sound-effects bus.</summary>
    public static AudioBus SfxBus => GetBus(AudioBusId.Sfx);

    /// <summary>The default voice/dialogue bus.</summary>
    public static AudioBus VoiceBus => GetBus(AudioBusId.Voice);

    /// <summary>The default user-interface bus.</summary>
    public static AudioBus UIBus => GetBus(AudioBusId.UI);

    /// <summary>Return a typed handle for a generated bus identifier.</summary>
    public static AudioBus GetBus(AudioBusId id) => new(id);

    public static unsafe AudioBus GetBus(string path)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(path);
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(path, nameof(path));
        uint id;
        fixed (byte* data = bytes)
            AudioInterop.Check(
                NativeMethods.acacia_audio_mixer_find_bus((IntPtr)data, bytes.Length, (IntPtr)(&id)),
                "Audio bus lookup failed"
            );
        return GetBus(new AudioBusId(id));
    }

    public static unsafe AudioVca GetVca(string name)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(name);
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(name, nameof(name));
        uint id;
        fixed (byte* data = bytes)
            AudioInterop.Check(
                NativeMethods.acacia_audio_vca_find((IntPtr)data, bytes.Length, (IntPtr)(&id)),
                "Audio VCA lookup failed"
            );
        return new AudioVca(new AudioVcaId(id));
    }

    public static unsafe IReadOnlyList<AudioBus> GetAllBuses()
    {
        int count = NativeMethods.acacia_audio_mixer_get_bus_count();
        if (count < 0)
            throw AudioException.Failure("Audio bus enumeration failed");
        var buses = new AudioBus[count];
        for (uint index = 0; index < count; index++)
        {
            uint id;
            AudioInterop.Check(
                NativeMethods.acacia_audio_mixer_get_bus_at(index, (IntPtr)(&id)),
                "Audio bus enumeration failed"
            );
            buses[index] = GetBus(new AudioBusId(id));
        }
        return buses;
    }

    public static IReadOnlyList<AudioVca> GetAllVcas()
    {
        int count = NativeMethods.acacia_audio_vca_count();
        if (count < 0)
            throw AudioException.Failure("Audio VCA enumeration failed");
        var vcas = new AudioVca[count];
        for (uint index = 0; index < count; index++)
            vcas[index] = new AudioVca(new AudioVcaId(index + 1));
        return vcas;
    }

    private const int MinSpectrumWindow = 128;
    private const int MaxSpectrumWindow = 16_384;

    private static void RequireSpectrumWindow(int windowSize) =>
        AudioGuards.RequireParameter(
            windowSize is >= MinSpectrumWindow and <= MaxSpectrumWindow && BitOperations.IsPow2(windowSize),
            "window_size",
            "must be a power of two in 128..=16384"
        );

    /// <summary>Analyze post-fader mono-downmixed spectral flux with one hop of peak-picking lookahead.</summary>
    public static void StartOnset(AudioBusId bus, AudioOnsetOptions options)
    {
        AudioGuards.RequireParameter(
            options.HopSize >= 1
                && options.HopSize <= options.WindowSize
                && options.Sensitivity is >= 0f and <= 100f
                && options.HistoryMs is >= 1f and <= 10000f
                && options.MinIntervalMs is >= 0f and <= 10000f
                && options.SilenceDb is >= -160f and <= 0f
                && options.EventCapacity is >= 1 and <= 4096,
            "onset",
            "requires a positive hop no larger than the FFT window, sensitivity 0..=100, history 1..=10000 ms, "
                + "interval 0..=10000 ms, silence -160..=0 dBFS, and capacity 1..=4096"
        );
        RequireSpectrumWindow(options.WindowSize);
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
            throw AudioException.Failure("Audio onset read failed");
        return status == 0
            ? null
            : new AudioOnsetSnapshot(
                value.Flux,
                value.Threshold,
                value.Rms,
                (int)value.SampleRate,
                value.DspSample,
                value.Sequence,
                (long)value.OnsetCount,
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
            throw AudioException.Failure("Audio onset event read failed");
        return status == 0 ? null : new AudioOnsetEvent(value.DspSample, value.Strength, (int)value.SampleRate);
    }

    public static void StartEnvelope(AudioBusId bus, AudioEnvelopeOptions options)
    {
        AudioGuards.RequireEnvelope(options, nameof(options));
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
            throw AudioException.Failure("Audio envelope read failed");
        return status == 0
            ? null
            : new AudioEnvelopeSnapshot(value.Level, (int)value.SampleRate, value.DspSample, value.Sequence);
    }

    /// <summary>Start post-fader constant-Q analysis. Kernels are prepared before installation.</summary>
    public static void StartConstantQ(AudioBusId bus, AudioConstantQOptions options)
    {
        AudioGuards.RequireParameter(
            float.IsFinite(options.MinHz)
                && options.MinHz > 0f
                && options.Bands is >= 1 and <= 256
                && options.BandsPerOctave is >= 1 and <= 96
                && options.HopSize is >= 1 and <= 65536,
            "constant_q",
            "requires positive finite min_hz, 1..=256 bands, 1..=96 bands per octave, and 1..=65536 hop frames"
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
        RequireSpectrumWindow(options.WindowSize);
        EnumGuards.ThrowIfUndefined(options.Window, $"{nameof(options)}.{nameof(AudioSpectrumOptions.Window)}");
        AudioGuards.RequireParameter(
            options.HopSize >= 0 && options.HopSize <= options.WindowSize,
            "hop_size",
            "must be at most the window size"
        );
        AudioGuards.RequireParameter(
            float.IsFinite(options.MinHz)
                && options.MinHz >= 0f
                && (options.MaxHz is not float maxHz || (float.IsFinite(maxHz) && maxHz >= options.MinHz)),
            "frequency_range",
            "must be finite and within 0..=Nyquist, with min <= max"
        );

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
            throw AudioException.Failure("Audio loudness read failed");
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

    /// <summary>
    /// Pause or resume an open file. Paused blocks are omitted; resuming continues the same file without inserting
    /// silence.
    /// </summary>
    public static void SetCapturePaused(AudioBusId bus, bool paused) =>
        AudioInterop.Check(
            NativeMethods.acacia_audio_mixer_set_capture_paused(bus.Value, paused ? (byte)1 : (byte)0),
            "Audio capture pause failed"
        );

    /// <summary>
    /// Write the bus's post-fader output to a WAV file at <paramref name="path"/>, at the output's rate and channel
    /// count,
    /// until <see cref="StopCapture"/>. The file is created here; a capture already running on the bus is closed first.
    /// A
    /// build with the <c>audio_wav</c> knob off throws.
    /// </summary>
    public static void StartCapture(AudioBusId bus, string path, AudioCaptureOptions options)
    {
        EnumGuards.ThrowIfUndefined(options.Format, $"{nameof(options)}.{nameof(AudioCaptureOptions.Format)}");
        AudioGuards.RequireParameter(options.BufferMs > 0, "buffer_ms", "must be longer than zero");
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(path, nameof(path));
        fixed (byte* data = bytes)
        {
            AudioInterop.Check(
                NativeMethods.acacia_audio_mixer_start_capture(
                    bus.Value,
                    (IntPtr)data,
                    bytes.Length,
                    (byte)options.Format,
                    (uint)options.BufferMs
                ),
                "Audio capture start failed"
            );
        }
    }

    /// <summary>
    /// Close the bus's file and report where the capture ended, or null when no capture runs on the bus.
    /// </summary>
    public static AudioCaptureStatus? StopCapture(AudioBusId bus)
    {
        FfiAudioCaptureStatus value;
        int status = NativeMethods.acacia_audio_mixer_stop_capture(bus.Value, (IntPtr)(&value));
        if (status < 0)
            throw AudioException.Failure("Audio capture stop failed");
        if (status == 0)
            return null;
        // The mixer no longer holds the capture, so its error comes back through the last error.
        string? error = value.HasError != 0 ? NativeErrors.TakeLastError() ?? string.Empty : null;
        return new AudioCaptureStatus(value.Frames, value.DroppedFrames, value.Paused != 0, value.Finished != 0, error);
    }

    /// <summary>Whether a capture runs on the bus.</summary>
    public static bool IsCaptureRunning(AudioBusId bus) =>
        AudioInterop.ReadBool(
            NativeMethods.acacia_audio_mixer_is_capture_running(bus.Value),
            "Audio capture state read failed"
        );

    /// <summary>
    /// Where the bus's capture stands, or null without one. A capture whose writer failed stays until stopped, with its
    /// error set.
    /// </summary>
    public static AudioCaptureStatus? CaptureStatus(AudioBusId bus)
    {
        FfiAudioCaptureStatus value;
        int status = NativeMethods.acacia_audio_mixer_get_capture_status(bus.Value, (IntPtr)(&value));
        if (status < 0)
            throw AudioException.Failure("Audio capture status read failed");
        if (status == 0)
            return null;
        string? error =
            value.HasError != 0
                ? AudioInterop.ReadText(bus.Value, NativeMethods.acacia_audio_mixer_get_capture_error)
                : null;
        return new AudioCaptureStatus(value.Frames, value.DroppedFrames, value.Paused != 0, value.Finished != 0, error);
    }

    /// <summary>Subscribe to post-fader bus PCM. The master tap precedes the global master-volume control.</summary>
    public static unsafe AudioPcmSubscription SubscribePcm(AudioBusId bus, AudioPcmOptions? options = null)
    {
        AudioPcmOptions resolved = options ?? new AudioPcmOptions();
        resolved.Validate();
        ulong handle;
        AudioInterop.Check(
            NativeMethods.acacia_audio_mixer_subscribe_pcm(bus.Value, (uint)resolved.CapacityFrames, (IntPtr)(&handle)),
            "PCM subscription failed"
        );
        return new AudioPcmSubscription(handle);
    }

    /// <summary>Record post-fader bus PCM into a bounded take.</summary>
    public static unsafe AudioRecording StartRecording(AudioBusId bus, AudioRecordingOptions? options = null)
    {
        AudioRecordingOptions resolved = options ?? new AudioRecordingOptions();
        resolved.Validate();
        ulong handle;
        AudioInterop.Check(
            NativeMethods.acacia_audio_mixer_start_recording(bus.Value, (uint)resolved.MaxFrames, (IntPtr)(&handle)),
            "Bus recording failed"
        );
        return new AudioRecording(handle);
    }

    internal static void RegisterSnapshot(AudioSnapshotAsset snapshot)
    {
        ArgumentNullException.ThrowIfNull(snapshot);
        RuntimeReferenceGuards.RequireAssetId(snapshot.Id, nameof(snapshot));
        AudioInterop.Check(
            NativeMethods.acacia_audio_snapshot_register(snapshot.Handle),
            "Audio snapshot registration failed"
        );
    }

    /// <summary>
    /// Registers a snapshot and blends it in, over its authored fade-in unless <paramref name="fade"/> gives another
    /// one.
    /// </summary>
    public static void ActivateSnapshot(AudioSnapshotAsset snapshot, AudioFade? fade = null)
    {
        ArgumentNullException.ThrowIfNull(snapshot);
        _ = SnapshotFade(fade);
        string name = snapshot.Name;
        RegisterSnapshot(snapshot);
        ActivateSnapshot(name, fade);
    }

    /// <summary>
    /// Blends a registered snapshot in, over its authored fade-in unless <paramref name="fade"/> gives another one.
    /// </summary>
    public static unsafe void ActivateSnapshot(string name, AudioFade? fade = null)
    {
        ArgumentNullException.ThrowIfNull(name);
        (uint milliseconds, byte shape) = SnapshotFade(fade);
        AudioGuards.RequireEvent(name.Length != 0, "unknown snapshot ''");
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(name, nameof(name));
        fixed (byte* data = bytes)
            AudioInterop.Check(
                NativeMethods.acacia_audio_snapshot_activate((IntPtr)data, bytes.Length, milliseconds, shape),
                "Audio snapshot activation failed"
            );
    }

    /// <summary>
    /// Blends a snapshot out, over its authored fade-out unless <paramref name="fade"/> gives another one.
    /// </summary>
    public static void DeactivateSnapshot(AudioSnapshotAsset snapshot, AudioFade? fade = null)
    {
        ArgumentNullException.ThrowIfNull(snapshot);
        DeactivateSnapshot(snapshot.Name, fade);
    }

    /// <inheritdoc cref="DeactivateSnapshot(AudioSnapshotAsset, AudioFade?)"/>
    public static unsafe void DeactivateSnapshot(string name, AudioFade? fade = null)
    {
        ArgumentNullException.ThrowIfNull(name);
        (uint milliseconds, byte shape) = SnapshotFade(fade);
        AudioGuards.RequireEvent(name.Length != 0, "unknown active snapshot ''");
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(name, nameof(name));
        fixed (byte* data = bytes)
            AudioInterop.Check(
                NativeMethods.acacia_audio_snapshot_deactivate((IntPtr)data, bytes.Length, milliseconds, shape),
                "Audio snapshot deactivation failed"
            );
    }

    /// <summary>Shape 255 leaves the fade to the snapshot.</summary>
    private static (uint Milliseconds, byte Shape) SnapshotFade(AudioFade? fade) =>
        fade is { } chosen
            ? (AudioGuards.FadeMilliseconds(chosen, nameof(fade)), (byte)chosen.Shape)
            : (0, byte.MaxValue);

    public static unsafe bool IsSnapshotActive(string name)
    {
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(name, nameof(name));
        fixed (byte* data = bytes)
            return AudioInterop.ReadBool(
                NativeMethods.acacia_audio_snapshot_is_active((IntPtr)data, bytes.Length),
                "Audio snapshot state read failed"
            );
    }
}
