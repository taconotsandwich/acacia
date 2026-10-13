namespace Acacia.Engine;

public static unsafe partial class AudioInput
{
    private const ushort MaxChannels = 64;

    public static IDisposable OnDeviceLost(Action<AudioInputSessionId> callback) => AudioEventDispatcher.OnInputDeviceLost(callback);
    public static IDisposable OnPermissionChanged(Action<AudioInputPermission> callback) => AudioEventDispatcher.OnInputPermissionChanged(callback);

    /// <summary>Whether the app may open the microphone, as of this frame. Linux and Windows always grant it.</summary>
    public static AudioInputPermission Permission
    {
        get
        {
            byte code = NativeMethods.acacia_audio_input_get_permission();
            if (code > (byte)AudioInputPermission.Denied)
                throw new InvalidOperationException(NativeErrors.Describe("Audio input permission read failed"));
            return (AudioInputPermission)code;
        }
    }

    /// <summary>
    /// Ask the user for the microphone. An undetermined permission turns pending and the answer arrives through
    /// <see cref="OnPermissionChanged"/>; a permission the platform will not ask for any more throws, and the user has to
    /// grant it in the system settings.
    /// </summary>
    public static void RequestPermission() =>
        AudioInterop.Check(NativeMethods.acacia_audio_input_request_permission(), "Audio input permission request failed");

    /// <summary>Open an independently owned capture session. Anything but a granted permission throws.</summary>
    public static AudioInputSession Open(AudioInputOptions options, AudioMemory memory)
    {
        if (options.Channels > MaxChannels)
            throw new ArgumentOutOfRangeException($"{nameof(options)}.{nameof(AudioInputOptions.Channels)}", options.Channels, "Channels must be at most 64.");
        if (options.SourceChannel >= MaxChannels)
            throw new ArgumentOutOfRangeException($"{nameof(options)}.{nameof(AudioInputOptions.SourceChannel)}", options.SourceChannel, "SourceChannel must be below 64.");
        if (options.SampleRate == 0)
            throw new ArgumentOutOfRangeException($"{nameof(options)}.{nameof(AudioInputOptions.SampleRate)}", options.SampleRate, "SampleRate must be above zero.");
        if (options.LatencyMs == 0)
            throw new ArgumentOutOfRangeException($"{nameof(options)}.{nameof(AudioInputOptions.LatencyMs)}", options.LatencyMs, "LatencyMs must be longer than zero.");

        if (options.Processing.EchoCancellation > AudioInputProcessingMode.RequireDisabled ||
            options.Processing.NoiseSuppression > AudioInputProcessingMode.RequireDisabled ||
            options.Processing.AutomaticGainControl > AudioInputProcessingMode.RequireDisabled)
            throw new ArgumentOutOfRangeException(nameof(options), "Unknown input processing mode.");
        byte[]? device = options.Device is null ? null
            : RuntimeReferenceGuards.GetUtf8Bytes(options.Device, $"{nameof(options)}.{nameof(AudioInputOptions.Device)}");
        ArgumentNullException.ThrowIfNull(memory);
        ulong memoryHandle = memory.RequireHandle();
        uint sampleRate = options.SampleRate ?? 0;
        ulong session;
        fixed (byte* data = device)
        {
            AudioInterop.Check(
                NativeMethods.acacia_audio_input_open(memoryHandle, (IntPtr)data, device?.Length ?? 0, options.Channels, options.SourceChannel is ushort channel ? channel : -1, sampleRate, options.LatencyMs, options.BufferSize, (byte)options.Processing.EchoCancellation, (byte)options.Processing.NoiseSuppression, (byte)options.Processing.AutomaticGainControl, (IntPtr)(&session)),
                "Audio input open failed");
        }
        return new AudioInputSession(session);
    }

    public static AudioInputProcessingCapabilities ProcessingCapabilities
    {
        get
        {
            FfiAudioInputProcessingCapabilities value;
            AudioInterop.Check(NativeMethods.acacia_audio_input_get_processing_capabilities((IntPtr)(&value)), "Input processing capability query failed");
            return new(value.EchoCancellation != 0, value.NoiseSuppression != 0, value.AutomaticGainControl != 0);
        }
    }

    public static void CloseAll() =>
        AudioInterop.Check(NativeMethods.acacia_audio_input_close_all(), "Audio input close failed");

    public static string? PermissionError
    {
        get
        {
            string error = AudioInterop.ReadText(0, (_, buffer, capacity) => NativeMethods.acacia_audio_input_get_permission_error(buffer, capacity));
            return error.Length == 0 ? null : error;
        }
    }
}

public readonly record struct AudioInputSessionId(ulong Value);

public sealed unsafe class AudioInputSession : IDisposable
{
    private readonly ulong _handle;
    private int _disposed;
    private delegate int InputTextReader(ulong session, IntPtr buffer, int capacity);

    internal AudioInputSession(ulong handle)
    {
        if (handle == 0) throw new ArgumentException("Audio input session must not be zero.", nameof(handle));
        _handle = handle;
    }

    public AudioInputSessionId Id => new(_handle);

    /// <summary>Record native-device PCM independently of normal reads and monitoring.</summary>
    public AudioRecording StartRecording(AudioRecordingOptions? options = null)
    {
        AudioRecordingOptions resolved = options ?? new AudioRecordingOptions();
        resolved.Validate();
        ulong handle;
        AudioInterop.Check(NativeMethods.acacia_audio_input_start_recording(RequireSession(), resolved.MaxFrames, (IntPtr)(&handle)), "Input recording failed");
        return new AudioRecording(handle);
    }

    /// <summary>Record stable-format input into new WAV and timing files without per-frame reads. Requires audio_wav.</summary>
    public AudioFileRecording StartFileRecording(string path, AudioFileRecordingOptions? options = null)
    {
        AudioFileRecordingOptions resolved = options ?? new AudioFileRecordingOptions();
        resolved.Validate();
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(path, nameof(path));
        fixed (byte* data = bytes)
        {
            ulong handle;
            AudioInterop.Check(NativeMethods.acacia_audio_input_start_file_recording(RequireSession(),
                (IntPtr)data, bytes.Length, (byte)resolved.Format, resolved.BufferMs, resolved.MaxFrames,
                (IntPtr)(&handle)), "Input file recording failed");
            return new AudioFileRecording(handle);
        }
    }

    /// <summary>Subscribe to device-format capture PCM before the main reader's conversion. Reads and overflow are independent.</summary>
    public AudioPcmSubscription SubscribePcm(AudioPcmOptions? options = null)
    {
        AudioPcmOptions resolved = options ?? new AudioPcmOptions();
        resolved.Validate();
        ulong handle;
        AudioInterop.Check(NativeMethods.acacia_audio_input_subscribe_pcm(RequireSession(), resolved.CapacityFrames, (IntPtr)(&handle)), "Input PCM subscription failed");
        return new AudioPcmSubscription(handle);
    }

    public IDisposable OnDeviceLost(Action callback)
    {
        ArgumentNullException.ThrowIfNull(callback);
        RequireSession();
        return AudioInput.OnDeviceLost(id => { if (id == Id && Volatile.Read(ref _disposed) == 0) callback(); });
    }

    public void Dispose()
    {
        if (Interlocked.Exchange(ref _disposed, 1) == 0)
            AudioInterop.Check(NativeMethods.acacia_audio_input_release(_handle), "Audio input release failed");
    }

    private ulong RequireSession()
    {
        ObjectDisposedException.ThrowIf(Volatile.Read(ref _disposed) != 0, this);
        return _handle;
    }

    /// <summary>Close the device. Frames still in the ring are gone; a monitor voice plays out what it has queued and ends.</summary>
    public void Stop() => AudioInterop.Check(NativeMethods.acacia_audio_input_stop(RequireSession()), "Audio input stop failed");

    public bool IsCapturing =>
        AudioInterop.ReadBool(NativeMethods.acacia_audio_input_is_capturing(RequireSession()), "Audio input state read failed");

    /// <summary>Live delivery is suspended during manual rendering or an OS interruption.
    /// The session remains open and queued samples can still be read.</summary>
    public bool IsSuspended =>
        AudioInterop.ReadBool(NativeMethods.acacia_audio_input_is_suspended(RequireSession()), "Audio input suspension read failed");

    /// <summary>The format of the running capture; null when idle.</summary>
    public AudioInputFormat? Format
    {
        get
        {
            FfiAudioInputFormat value;
            int status = NativeMethods.acacia_audio_input_get_format(RequireSession(), (IntPtr)(&value));
            if (status < 0)
                throw new InvalidOperationException(NativeErrors.Describe("Audio input format read failed"));
            if (status == 0)
                return null;
            return new AudioInputFormat(
                ReadInputText(NativeMethods.acacia_audio_input_get_device_id),
                ReadInputText(NativeMethods.acacia_audio_input_get_device_name),
                value.DeviceSampleRate,
                value.DeviceChannels,
                value.CaptureSampleRate,
                value.CaptureChannels,
                value.SampleRate,
                value.Channels,
                AudioStreamBuffering.FromNative(value.Buffering));
        }
    }

    /// <summary>Frames waiting in the ring, at the stable capture rate.</summary>
    public int AvailableFrames
    {
        get
        {
            int frames = NativeMethods.acacia_audio_input_available_frames(RequireSession());
            if (frames < 0)
                throw new InvalidOperationException(NativeErrors.Describe("Audio input frame count read failed"));
            return frames;
        }
    }

    /// <summary>
    /// Read whole frames into <paramref name="destination"/>, interleaved at the delivered channel count, and return metadata
    /// for the frames written. An idle input reads nothing. The read that finds the device gone closes the capture and throws once.
    /// </summary>
    public AudioPcmRead Read(Span<float> destination)
    {
        fixed (float* data = destination)
        {
            FfiAudioPcmRead read;
            AudioInterop.Check(NativeMethods.acacia_audio_input_read(RequireSession(), (IntPtr)data, destination.Length, (IntPtr)(&read)),
                "Audio input read failed");
            return AudioPcmRead.FromNative(read);
        }
    }

    public AudioInputPosition Position
    {
        get
        {
            FfiAudioInputPosition value;
            AudioInterop.Check(NativeMethods.acacia_audio_input_get_position(RequireSession(), (IntPtr)(&value)), "Audio input position read failed");
            return new AudioInputPosition(value.Captured, value.Consumed, value.DspSample);
        }
    }

    public AudioInputDiagnostics Diagnostics
    {
        get
        {
            FfiAudioInputDiagnostics value;
            AudioInterop.Check(NativeMethods.acacia_audio_input_get_diagnostics(RequireSession(), (IntPtr)(&value)), "Audio input diagnostics read failed");
            return new AudioInputDiagnostics(value.OverflowFrames, value.Overflows, value.MonitorOverflowFrames, value.MonitorUnderrunFrames);
        }
    }

    /// <summary>The host's message from the last lost device or failed permission poll, until the next start; null when there is none.</summary>
    public string? Error
    {
        get
        {
            string error = ReadInputText(NativeMethods.acacia_audio_input_get_error);
            return error.Length == 0 ? null : error;
        }
    }

    /// <summary>
    /// Play the microphone on a bus and return the voice, which plays like any other: volume, pan, pause, stop. A running
    /// monitor is replaced. The voice ends on its own when the capture stops or the device is lost.
    /// </summary>
    public AudioVoice Monitor(AudioInputMonitorOptions options)
    {
        AudioGuards.RequireNonNegative(options.Volume, $"{nameof(options)}.{nameof(AudioInputMonitorOptions.Volume)}");
        AudioGuards.RequireFade(options.FadeIn, $"{nameof(options)}.{nameof(AudioInputMonitorOptions.FadeIn)}");
        if (options.LatencyMs == 0)
            throw new ArgumentOutOfRangeException($"{nameof(options)}.{nameof(AudioInputMonitorOptions.LatencyMs)}", options.LatencyMs, "LatencyMs must be longer than zero.");

        if (options.Drift is { } drift)
        {
            if (!float.IsFinite(drift.MaxCorrectionPpm) || drift.MaxCorrectionPpm < 1f || drift.MaxCorrectionPpm > 10_000f)
                throw new ArgumentOutOfRangeException(nameof(options), "Drift correction must be finite and in 1..=10000 ppm.");
            if (!float.IsFinite(drift.ResponseSeconds) || drift.ResponseSeconds < 0.1f || drift.ResponseSeconds > 60f)
                throw new ArgumentOutOfRangeException(nameof(options), "Drift response must be finite and in 0.1..=60 seconds.");
        }
        uint fadeMs = AudioGuards.SecondsToMilliseconds(options.FadeIn.Seconds, $"{nameof(options)}.{nameof(AudioInputMonitorOptions.FadeIn)}");
        using var concurrency = new AudioConcurrencyPins(options.Concurrency);
        uint voice;
        AudioInterop.Check(
            NativeMethods.acacia_audio_input_monitor(RequireSession(), options.Bus.Value, options.Volume, options.Priority, fadeMs, (byte)options.FadeIn.Shape, options.LatencyMs, options.Drift?.MaxCorrectionPpm ?? 0f, options.Drift?.ResponseSeconds ?? 0f, concurrency.Pointer, (IntPtr)(&voice)),
            "Audio input monitor failed");
        return new AudioVoice(voice);
    }

    /// <summary>Stop the monitor voice behind <paramref name="fade"/>. The capture keeps running.</summary>
    public void StopMonitor(AudioFade fade = default)
    {
        AudioGuards.RequireFade(fade, nameof(fade));
        uint fadeMs = AudioGuards.SecondsToMilliseconds(fade.Seconds, nameof(fade));
        AudioInterop.Check(NativeMethods.acacia_audio_input_stop_monitor(RequireSession(), fadeMs, (byte)fade.Shape), "Audio input monitor stop failed");
    }

    /// <summary>The voice playing the microphone, while one is.</summary>
    public AudioVoice? MonitorVoice
    {
        get
        {
            uint voice;
            int status = NativeMethods.acacia_audio_input_get_monitor_voice(RequireSession(), (IntPtr)(&voice));
            if (status < 0)
                throw new InvalidOperationException(NativeErrors.Describe("Audio input monitor voice read failed"));
            return status == 0 ? null : new AudioVoice(voice);
        }
    }

    public AudioInputProcessingStatus? ProcessingStatus
    {
        get
        {
            FfiAudioInputProcessingStatus value;
            int status = NativeMethods.acacia_audio_input_get_processing_status(RequireSession(), (IntPtr)(&value));
            if (status < 0)
                throw new InvalidOperationException(NativeErrors.Describe("Input processing status query failed"));
            return status == 0 ? null : new AudioInputProcessingStatus((AudioInputProcessingState)value.EchoCancellation, (AudioInputProcessingState)value.NoiseSuppression, (AudioInputProcessingState)value.AutomaticGainControl);
        }
    }

    public AudioInputDriftStatus? MonitorDrift
    {
        get
        {
            FfiAudioInputDriftStatus value;
            int status = NativeMethods.acacia_audio_input_get_monitor_drift(RequireSession(), (IntPtr)(&value));
            if (status < 0)
                throw new InvalidOperationException(NativeErrors.Describe("Audio input drift read failed"));
            return status == 0 ? null : new AudioInputDriftStatus(value.CorrectionPpm, value.BufferedFrames, value.TargetFrames, value.Limited != 0);
        }
    }

    private string ReadInputText(InputTextReader reader) =>
        AudioInterop.ReadText(0, (_, buffer, capacity) => reader(RequireSession(), buffer, capacity));
}
