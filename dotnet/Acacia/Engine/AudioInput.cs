namespace Acacia.Engine;

public static unsafe partial class AudioInput
{
    private const ushort MaxChannels = 8;

    private delegate int InputTextReader(IntPtr buffer, int capacity);

    public static IDisposable OnDeviceLost(Action callback) => AudioEventDispatcher.OnInputDeviceLost(callback);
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

    /// <summary>Open the device and start capturing; a running capture stops first. Anything but a granted permission throws.</summary>
    public static void Start(AudioInputOptions options)
    {
        if (options.Channels > MaxChannels)
            throw new ArgumentOutOfRangeException($"{nameof(options)}.{nameof(AudioInputOptions.Channels)}", options.Channels, "Channels must be at most 8.");
        if (options.SampleRate == 0)
            throw new ArgumentOutOfRangeException($"{nameof(options)}.{nameof(AudioInputOptions.SampleRate)}", options.SampleRate, "SampleRate must be above zero.");
        if (options.LatencyMs == 0)
            throw new ArgumentOutOfRangeException($"{nameof(options)}.{nameof(AudioInputOptions.LatencyMs)}", options.LatencyMs, "LatencyMs must be longer than zero.");

        uint sampleRate = options.SampleRate ?? 0;
        if (options.Device is null)
        {
            AudioInterop.Check(
                NativeMethods.acacia_audio_input_start(IntPtr.Zero, 0, options.Channels, sampleRate, options.LatencyMs, options.BufferSize),
                "Audio input start failed");
            return;
        }
        byte[] device = RuntimeReferenceGuards.GetUtf8Bytes(options.Device, $"{nameof(options)}.{nameof(AudioInputOptions.Device)}");
        fixed (byte* data = device)
        {
            AudioInterop.Check(
                NativeMethods.acacia_audio_input_start((IntPtr)data, device.Length, options.Channels, sampleRate, options.LatencyMs, options.BufferSize),
                "Audio input start failed");
        }
    }

    /// <summary>Close the device. Frames still in the ring are gone; a monitor voice plays out what it has queued and ends.</summary>
    public static void Stop() => AudioInterop.Check(NativeMethods.acacia_audio_input_stop(), "Audio input stop failed");

    public static bool IsCapturing =>
        AudioInterop.ReadBool(NativeMethods.acacia_audio_input_is_capturing(), "Audio input state read failed");

    /// <summary>The format of the running capture; null when idle.</summary>
    public static AudioInputFormat? Format
    {
        get
        {
            FfiAudioInputFormat value;
            int status = NativeMethods.acacia_audio_input_get_format((IntPtr)(&value));
            if (status < 0)
                throw new InvalidOperationException(NativeErrors.Describe("Audio input format read failed"));
            if (status == 0)
                return null;
            return new AudioInputFormat(
                ReadInputText(NativeMethods.acacia_audio_input_get_device_id),
                ReadInputText(NativeMethods.acacia_audio_input_get_device_name),
                value.DeviceSampleRate,
                value.DeviceChannels,
                value.SampleRate,
                value.Channels);
        }
    }

    /// <summary>Frames waiting in the ring, at the device rate.</summary>
    public static int AvailableFrames
    {
        get
        {
            int frames = NativeMethods.acacia_audio_input_available_frames();
            if (frames < 0)
                throw new InvalidOperationException(NativeErrors.Describe("Audio input frame count read failed"));
            return frames;
        }
    }

    /// <summary>
    /// Read whole frames into <paramref name="destination"/>, interleaved at the delivered channel count, and return how
    /// many were written. An idle input reads nothing. The read that finds the device gone closes the capture and throws once.
    /// </summary>
    public static int Read(Span<float> destination)
    {
        fixed (float* data = destination)
        {
            int frames = NativeMethods.acacia_audio_input_read((IntPtr)data, destination.Length);
            if (frames < 0)
                throw new InvalidOperationException(NativeErrors.Describe("Audio input read failed"));
            return frames;
        }
    }

    public static AudioInputPosition Position
    {
        get
        {
            FfiAudioInputPosition value;
            AudioInterop.Check(NativeMethods.acacia_audio_input_get_position((IntPtr)(&value)), "Audio input position read failed");
            return new AudioInputPosition(value.Captured, value.Consumed, value.DspSample);
        }
    }

    public static AudioInputDiagnostics Diagnostics
    {
        get
        {
            FfiAudioInputDiagnostics value;
            AudioInterop.Check(NativeMethods.acacia_audio_input_get_diagnostics((IntPtr)(&value)), "Audio input diagnostics read failed");
            return new AudioInputDiagnostics(value.OverflowFrames, value.Overflows, value.MonitorOverflowFrames, value.MonitorUnderrunFrames);
        }
    }

    /// <summary>The host's message from the last lost device or failed permission poll, until the next start; null when there is none.</summary>
    public static string? Error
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
    public static AudioVoice Monitor(AudioInputMonitorOptions options)
    {
        AudioGuards.RequireNonNegative(options.Volume, $"{nameof(options)}.{nameof(AudioInputMonitorOptions.Volume)}");
        AudioGuards.RequireFade(options.FadeIn, $"{nameof(options)}.{nameof(AudioInputMonitorOptions.FadeIn)}");
        if (options.LatencyMs == 0)
            throw new ArgumentOutOfRangeException($"{nameof(options)}.{nameof(AudioInputMonitorOptions.LatencyMs)}", options.LatencyMs, "LatencyMs must be longer than zero.");

        uint fadeMs = AudioGuards.SecondsToMilliseconds(options.FadeIn.Seconds, $"{nameof(options)}.{nameof(AudioInputMonitorOptions.FadeIn)}");
        uint voice;
        AudioInterop.Check(
            NativeMethods.acacia_audio_input_monitor(options.Bus.Value, options.Volume, options.Priority, fadeMs, (byte)options.FadeIn.Shape, options.LatencyMs, (IntPtr)(&voice)),
            "Audio input monitor failed");
        return new AudioVoice(voice);
    }

    /// <summary>Stop the monitor voice behind <paramref name="fade"/>. The capture keeps running.</summary>
    public static void StopMonitor(AudioFade fade = default)
    {
        AudioGuards.RequireFade(fade, nameof(fade));
        uint fadeMs = AudioGuards.SecondsToMilliseconds(fade.Seconds, nameof(fade));
        AudioInterop.Check(NativeMethods.acacia_audio_input_stop_monitor(fadeMs, (byte)fade.Shape), "Audio input monitor stop failed");
    }

    /// <summary>The voice playing the microphone, while one is.</summary>
    public static AudioVoice? MonitorVoice
    {
        get
        {
            uint voice;
            int status = NativeMethods.acacia_audio_input_get_monitor_voice((IntPtr)(&voice));
            if (status < 0)
                throw new InvalidOperationException(NativeErrors.Describe("Audio input monitor voice read failed"));
            return status == 0 ? null : new AudioVoice(voice);
        }
    }

    private static string ReadInputText(InputTextReader reader) =>
        AudioInterop.ReadText(0, (_, buffer, capacity) => reader(buffer, capacity));
}
