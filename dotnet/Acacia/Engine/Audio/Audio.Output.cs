namespace Acacia.Engine.Audio;

public static unsafe partial class Audio
{
    internal static AudioBackend? OutputFallbackBackend
    {
        get
        {
            int value = NativeMethods.acacia_audio_get_output_fallback_backend();
            if (value == 255)
                return null;
            if (value < 0 || value > byte.MaxValue || !EnumGuards.IsDefined((AudioBackend)value))
                throw AudioException.Failure("Audio fallback backend read failed");
            return (AudioBackend)value;
        }
        set
        {
            if (value is { } backend)
                EnumGuards.ThrowIfUndefined(backend, nameof(value));
            AudioInterop.Check(
                NativeMethods.acacia_audio_set_output_fallback_backend(
                    value is { } selected ? (byte)selected : (byte)255
                ),
                "Audio fallback backend change failed"
            );
        }
    }

    private delegate int OutputTextReader(IntPtr buffer, int capacity);

    /// <summary>
    /// System interruption state. Device availability and the application's mixer pause have separate queries.
    /// </summary>
    public static AudioSessionState SessionState
    {
        get
        {
            int state = NativeMethods.acacia_audio_get_session_state();
            if (state < 0 || state > (int)AudioSessionState.Unavailable)
                throw AudioException.Failure("Audio session state read failed");
            return (AudioSessionState)state;
        }
    }

    /// <summary>Last session or device failure; cleared by a new activation or platform transition.</summary>
    public static string? SessionError
    {
        get
        {
            string error = ReadOutputText(NativeMethods.acacia_audio_get_session_error);
            return error.Length == 0 ? null : error;
        }
    }

    /// <summary>
    /// Request activation after an interruption requiring application consent. Completion raises OnSessionStateChanged.
    /// Preserves Paused; refused while the OS interruption is active.
    /// </summary>
    public static void ResumeSession() =>
        AudioInterop.Check(NativeMethods.acacia_audio_resume_session(), "Audio session resume failed");

    public static IDisposable OnSessionStateChanged(Action<AudioSessionChange> callback) =>
        AudioEventDispatcher.OnSessionStateChanged(callback);

    public static IDisposable OnOutputDeviceChanged(Action callback) =>
        AudioEventDispatcher.OnOutputDeviceChanged(callback);

    public static IDisposable OnOutputDeviceFailed(Action callback) =>
        AudioEventDispatcher.OnOutputDeviceFailed(callback);

    /// <summary>
    /// Whether this runtime supports explicit output-device selection. This reports API support, not permission or
    /// availability of a particular device. Browsers require a realtime context supporting AudioContext.setSinkId.
    /// </summary>
    public static bool OutputDeviceSelectionSupported =>
        AudioInterop.ReadBool(
            NativeMethods.acacia_audio_output_device_selection_supported(),
            "Audio output selection capability read failed"
        );

    /// <summary>
    /// The fixed mixer format used by DSP samples and PCM taps, including offline rendering; null before a renderer is
    /// installed.
    /// </summary>
    public static AudioPcmFormat? MixFormat
    {
        get
        {
            FfiAudioPcmFormat value;
            int status = NativeMethods.acacia_audio_get_mix_format((IntPtr)(&value));
            if (status < 0)
                throw AudioException.Failure("Audio mixer format read failed");
            return status == 0 ? null : new AudioPcmFormat((int)value.SampleRate, value.Channels);
        }
    }

    /// <summary>The speaker layout of the mixer format; null before a renderer is installed.</summary>
    public static AudioSpeakerLayout? MixLayout
    {
        get
        {
            FfiAudioSpeakerLayout value;
            int status = NativeMethods.acacia_audio_get_mix_layout((IntPtr)(&value));
            if (status < 0)
                throw AudioException.Failure("Audio mixer layout read failed");
            return status == 0 ? null : AudioSpeakerLayout.FromNative(value);
        }
    }

    /// <summary>The device and format the output runs on; null without an open output.</summary>
    public static AudioOutputFormat? OutputFormat
    {
        get
        {
            FfiAudioOutputFormat value;
            int status = NativeMethods.acacia_audio_get_output_format((IntPtr)(&value));
            if (status < 0)
                throw AudioException.Failure("Audio output format read failed");
            if (status == 0)
                return null;
            string deviceId = ReadOutputText(NativeMethods.acacia_audio_get_output_device_id);
            string deviceName = ReadOutputText(NativeMethods.acacia_audio_get_output_device_name);
            return new AudioOutputFormat(
                deviceId,
                AudioBackends.Decode(value.Backend),
                deviceName,
                (int)value.SampleRate,
                value.Channels,
                AudioStreamBuffering.FromNative(value.Buffering)
            );
        }
    }

    /// <summary>
    /// The last device-switch or automatic-recovery failure; cleared by a new request or successful recovery. Native
    /// output loss retries the selected device, then the host default.
    /// </summary>
    public static string? OutputError
    {
        get
        {
            string error = ReadOutputText(NativeMethods.acacia_audio_get_output_error);
            return error.Length == 0 ? null : error;
        }
    }

    /// <summary>
    /// Ask for the output to move to <paramref name="deviceId"/>, an <see cref="AudioDeviceInfo.Id"/>, or to the host
    /// default
    /// when null. The engine applies it before the next frame and raises <see cref="OnOutputDeviceChanged"/> or
    /// <see cref="OnOutputDeviceFailed"/>; live voices and mixer state survive device changes. Browser selection
    /// completes
    /// asynchronously, and rapid pending requests coalesce to the latest target. Permission or device availability can
    /// reject a supported request.
    /// </summary>
    public static void SwitchOutputDevice(string? deviceId, AudioBackend? backend = null)
    {
        if (backend.HasValue)
            EnumGuards.ThrowIfUndefined(backend.Value, nameof(backend));
        byte selection = backend.HasValue ? (byte)backend.Value : (byte)255;
        if (deviceId is null)
        {
            AudioInterop.Check(
                NativeMethods.acacia_audio_switch_output_device(IntPtr.Zero, 0, selection),
                "Audio output device switch failed"
            );
            return;
        }
        AudioGuards.RequireParameter(!string.IsNullOrWhiteSpace(deviceId), "device", "must name a device or be None");
        byte[] bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(deviceId);
        fixed (byte* data = bytes)
            AudioInterop.Check(
                NativeMethods.acacia_audio_switch_output_device((IntPtr)data, bytes.Length, selection),
                "Audio output device switch failed"
            );
    }

    /// <summary>
    /// Opens a named output fed from a bus, post-fader. A failure leaves the main output running. A device without the
    /// mix rate is refused.
    /// </summary>
    public static void OpenSecondaryOutput(in SecondaryOutputConfig config)
    {
        if (config.Backend is { } backend)
            EnumGuards.ThrowIfUndefined(backend, nameof(config));
        byte selection = config.Backend is { } selected ? (byte)selected : (byte)255;
        string name = config.Name;
        string bus = config.Bus;
        string? deviceId = config.Device;
        AudioGuards.RequireParameter(name.Length > 0, "name", "must not be empty");
        AudioGuards.RequireParameter(bus.Length > 0, "bus", "must not be empty");
        AudioGuards.RequireParameter(deviceId is not { Length: 0 }, "device", "must not be empty");
        AudioGuards.RequireParameter(
            deviceId is null || !string.IsNullOrWhiteSpace(deviceId),
            "device",
            "must name a device or be None"
        );
        byte[] nameBytes = RuntimeReferenceGuards.GetUtf8Bytes(name, nameof(config));
        byte[] busBytes = RuntimeReferenceGuards.GetUtf8Bytes(bus, nameof(config));
        byte[] deviceBytes = deviceId is null ? [] : RuntimeReferenceGuards.StrictUtf8.GetBytes(deviceId);
        fixed (
            byte* nameData = nameBytes,
                busData = busBytes,
                deviceData = deviceBytes
        )
            AudioInterop.Check(
                NativeMethods.acacia_audio_output_open_secondary(
                    (IntPtr)nameData,
                    nameBytes.Length,
                    (IntPtr)busData,
                    busBytes.Length,
                    (IntPtr)deviceData,
                    deviceBytes.Length,
                    selection,
                    config.VolumeDb
                ),
                "Audio secondary output open failed"
            );
    }

    /// <summary>Stops and forgets a secondary output, and returns whether one had this name.</summary>
    public static bool CloseSecondaryOutput(string name)
    {
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(name, nameof(name));
        byte closed;
        fixed (byte* data = bytes)
            AudioInterop.Check(
                NativeMethods.acacia_audio_output_close_secondary((IntPtr)data, bytes.Length, (IntPtr)(&closed)),
                "Audio secondary output close failed"
            );
        return closed != 0;
    }

    /// <summary>
    /// Moves a secondary output's volume over a short ramp. The bus and the main output are not affected.
    /// </summary>
    public static void SetSecondaryOutputVolume(string name, float volumeDb)
    {
        ArgumentNullException.ThrowIfNull(name);
        // No secondary output opens under an empty name.
        AudioGuards.RequireParameter(name.Length > 0, "name", "no secondary output has this name");
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(name, nameof(name));
        fixed (byte* data = bytes)
            AudioInterop.Check(
                NativeMethods.acacia_audio_output_set_secondary_volume((IntPtr)data, bytes.Length, volumeDb),
                "Audio secondary output volume failed"
            );
    }

    /// <summary>
    /// Moves a device with the post-fader envelope of a bus: each motor runs at the level times its gain, clamped to 0
    /// to 1. A bus and a device each take one row. A meter already on this bus shares its analyzer, whose attack and
    /// release then win.
    /// </summary>
    public static void StartHapticBus(
        string bus,
        uint device,
        float lowGain = 1f,
        float highGain = 1f,
        AudioEnvelopeOptions envelope = default
    )
    {
        if (string.IsNullOrWhiteSpace(bus))
            throw AudioException.InvalidBus(bus);
        AudioGuards.RequireEnvelope(envelope, nameof(envelope));
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(bus, nameof(bus));
        fixed (byte* data = bytes)
            AudioInterop.Check(
                NativeMethods.acacia_audio_output_start_haptic(
                    (IntPtr)data,
                    bytes.Length,
                    device,
                    lowGain,
                    highGain,
                    envelope.AttackMs,
                    envelope.ReleaseMs,
                    (uint)envelope.HopSize,
                    (byte)envelope.Mode
                ),
                "Audio haptic bus start failed"
            );
    }

    /// <summary>
    /// Stops driving from a bus, and returns whether it drove a device. The next drive stops the device.
    /// </summary>
    public static bool StopHapticBus(string bus)
    {
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(bus, nameof(bus));
        byte stopped;
        fixed (byte* data = bytes)
            AudioInterop.Check(
                NativeMethods.acacia_audio_output_stop_haptic((IntPtr)data, bytes.Length, (IntPtr)(&stopped)),
                "Audio haptic bus stop failed"
            );
        return stopped != 0;
    }

    /// <summary>
    /// Ranks positioned voices on exactly this bus by priority and then age. Those over
    /// <see cref="AudioObjectConfig.MaxObjects"/> fold through the fallback; the rest keep their spatializer.
    /// No backend passes objects to the operating system.
    /// </summary>
    public static void SetAudioObjects(in AudioObjectConfig config)
    {
        string bus = config.Bus;
        AudioGuards.RequireParameter(bus.Length > 0, "bus", "must not be empty");
        if (string.IsNullOrWhiteSpace(bus))
            throw AudioException.InvalidBus(bus);
        AudioGuards.RequireParameter(config.MaxObjects >= 0, "max_objects", "must not be negative");
        AudioGuards.RequireSpatializer(config.Fallback);
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(bus, nameof(bus));
        byte[] renderer = RuntimeReferenceGuards.GetUtf8Bytes(config.Fallback.Name, nameof(config));
        fixed (byte* data = bytes)
        fixed (byte* name = renderer)
            AudioInterop.Check(
                NativeMethods.acacia_audio_output_set_objects(
                    (IntPtr)data,
                    bytes.Length,
                    (uint)config.MaxObjects,
                    (IntPtr)name,
                    renderer.Length
                ),
                "Audio objects configuration failed"
            );
    }

    /// <summary>
    /// Stops ranking audio objects. The next update returns every folded voice to the default spatializer.
    /// </summary>
    public static void ClearAudioObjects() =>
        AudioInterop.Check(NativeMethods.acacia_audio_output_clear_objects(), "Audio objects clear failed");

    /// <summary>The voices kept as objects and folded by the last update.</summary>
    public static (int Objects, int Folded) AudioObjectCounts
    {
        get
        {
            uint objects,
                folded;
            AudioInterop.Check(
                NativeMethods.acacia_audio_output_object_counts((IntPtr)(&objects), (IntPtr)(&folded)),
                "Audio object counts read failed"
            );
            return ((int)objects, (int)folded);
        }
    }

    private static string ReadOutputText(OutputTextReader reader) =>
        AudioInterop.ReadText(0, (_, buffer, capacity) => reader(buffer, capacity));
}
