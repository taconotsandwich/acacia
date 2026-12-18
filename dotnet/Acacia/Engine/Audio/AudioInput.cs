namespace Acacia.Engine.Audio;

public static unsafe partial class AudioInput
{
    private const ushort MaxChannels = 64;

    public static IDisposable OnDeviceLost(Action<AudioInputSessionId> callback) =>
        AudioEventDispatcher.OnInputDeviceLost(callback);

    public static IDisposable OnPermissionChanged(Action<AudioInputPermission> callback) =>
        AudioEventDispatcher.OnInputPermissionChanged(callback);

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
    /// <see cref="OnPermissionChanged"/>; a permission the platform will not ask for any more throws, and the user has
    /// to
    /// grant it in the system settings.
    /// </summary>
    public static void RequestPermission() =>
        AudioInterop.Check(
            NativeMethods.acacia_audio_input_request_permission(),
            "Audio input permission request failed"
        );

    /// <summary>Open an independently owned capture session. Anything but a granted permission throws.</summary>
    public static AudioInputSession Open(AudioInputOptions options)
    {
        using AudioMemory memory = AudioMemory.FromRuntime();
        return Open(options, memory);
    }

    internal static AudioInputSession Open(AudioInputOptions options, AudioMemory memory)
    {
        if (options.Channels > MaxChannels)
            throw new ArgumentOutOfRangeException(
                $"{nameof(options)}.{nameof(AudioInputOptions.Channels)}",
                options.Channels,
                "Channels must be at most 64."
            );
        if (options.SourceChannel >= MaxChannels)
            throw new ArgumentOutOfRangeException(
                $"{nameof(options)}.{nameof(AudioInputOptions.SourceChannel)}",
                options.SourceChannel,
                "SourceChannel must be below 64."
            );
        if (options.SampleRate == 0)
            throw new ArgumentOutOfRangeException(
                $"{nameof(options)}.{nameof(AudioInputOptions.SampleRate)}",
                options.SampleRate,
                "SampleRate must be above zero."
            );
        if (options.LatencyMs == 0)
            throw new ArgumentOutOfRangeException(
                $"{nameof(options)}.{nameof(AudioInputOptions.LatencyMs)}",
                options.LatencyMs,
                "LatencyMs must be longer than zero."
            );

        if (
            options.Processing.EchoCancellation > AudioInputProcessingMode.RequireDisabled
            || options.Processing.NoiseSuppression > AudioInputProcessingMode.RequireDisabled
            || options.Processing.AutomaticGainControl > AudioInputProcessingMode.RequireDisabled
        )
            throw new ArgumentOutOfRangeException(nameof(options), "Unknown input processing mode.");
        byte[]? device = options.Device is null
            ? null
            : RuntimeReferenceGuards.GetUtf8Bytes(
                options.Device,
                $"{nameof(options)}.{nameof(AudioInputOptions.Device)}"
            );
        ArgumentNullException.ThrowIfNull(memory);
        ulong memoryHandle = memory.RequireHandle();
        uint sampleRate = options.SampleRate ?? 0;
        ulong session;
        fixed (byte* data = device)
        {
            AudioInterop.Check(
                NativeMethods.acacia_audio_input_open(
                    memoryHandle,
                    (IntPtr)data,
                    device?.Length ?? 0,
                    options.Channels,
                    options.SourceChannel is ushort channel ? channel : -1,
                    sampleRate,
                    options.LatencyMs,
                    options.BufferSize,
                    (byte)options.Processing.EchoCancellation,
                    (byte)options.Processing.NoiseSuppression,
                    (byte)options.Processing.AutomaticGainControl,
                    (IntPtr)(&session)
                ),
                "Audio input open failed"
            );
        }
        return new AudioInputSession(session);
    }

    public static AudioInputProcessingCapabilities ProcessingCapabilities
    {
        get
        {
            FfiAudioInputProcessingCapabilities value;
            AudioInterop.Check(
                NativeMethods.acacia_audio_input_get_processing_capabilities((IntPtr)(&value)),
                "Input processing capability query failed"
            );
            return new(value.EchoCancellation != 0, value.NoiseSuppression != 0, value.AutomaticGainControl != 0);
        }
    }

    public static void CloseAll() =>
        AudioInterop.Check(NativeMethods.acacia_audio_input_close_all(), "Audio input close failed");

    public static string? PermissionError
    {
        get
        {
            string error = AudioInterop.ReadText(0, (_, buffer, capacity) =>
                NativeMethods.acacia_audio_input_get_permission_error(buffer, capacity)
            );
            return error.Length == 0 ? null : error;
        }
    }
}
