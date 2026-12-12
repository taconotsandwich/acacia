using System.Numerics;

namespace Acacia.Engine;

/// <summary>Operating-system ownership of audio, independent of the application's mixer pause.</summary>
public enum AudioSessionState : byte
{
    Active = 0,
    Interrupted = 1,
    ResumeRequired = 2,
    Resuming = 3,
    /// <summary>The platform media service is unavailable; wait for ResumeRequired before requesting activation.</summary>
    Unavailable = 4,
}

public enum AudioSessionReason : byte
{
    Unknown = 0, Interruption = 1, AppSuspended = 2, MicrophoneMuted = 3,
    RouteUnavailable = 4, MediaServicesLost = 5, MediaServicesReset = 6,
    AudioFocus = 7, BrowserSuspended = 8, BrowserFailure = 9, DeviceFailure = 10,
    RouteChanged = 11,
}

public enum AudioSessionRecovery : byte
{
    NotAttempted = 0, Pending = 1, Succeeded = 2, Failed = 3,
}

/// <summary>A retained session transition, including its cause and activation result.</summary>
public readonly record struct AudioSessionChange(AudioSessionState State, AudioSessionReason Reason, AudioSessionRecovery Recovery);

/// <summary>The device an open output runs on and the format it delivers; <see cref="DeviceId"/> is empty when the host reports none.</summary>
public readonly record struct AudioOutputFormat(string DeviceId, AudioBackend Backend, string DeviceName, uint SampleRate, ushort Channels, AudioStreamBuffering Buffering);

public static unsafe partial class Audio
{
    public static AudioBackend? OutputFallbackBackend
    {
        get
        {
            int value = NativeMethods.acacia_audio_get_output_fallback_backend();
            if (value == 255) return null;
            if (value < 0 || value > byte.MaxValue || !EnumGuards.IsDefined((AudioBackend)value))
                throw new InvalidOperationException(NativeErrors.Describe("Audio fallback backend read failed"));
            return (AudioBackend)value;
        }
        set
        {
            if (value is { } backend) EnumGuards.ThrowIfUndefined(backend, nameof(value));
            AudioInterop.Check(NativeMethods.acacia_audio_set_output_fallback_backend(value is { } selected ? (byte)selected : (byte)255),
                "Audio fallback backend change failed");
        }
    }

    private delegate int OutputTextReader(IntPtr buffer, int capacity);

    /// <summary>System interruption state. Device availability and the application's mixer pause have separate queries.</summary>
    public static AudioSessionState SessionState
    {
        get
        {
            int state = NativeMethods.acacia_audio_get_session_state();
            if (state < 0 || state > (int)AudioSessionState.Unavailable)
                throw new InvalidOperationException(NativeErrors.Describe("Audio session state read failed"));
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

    /// <summary>Request activation after an interruption requiring application consent. Completion raises OnSessionStateChanged. Preserves Paused; refused while the OS interruption is active.</summary>
    public static void ResumeSession() => AudioInterop.Check(NativeMethods.acacia_audio_resume_session(), "Audio session resume failed");

    public static IDisposable OnSessionStateChanged(Action<AudioSessionChange> callback) => AudioEventDispatcher.OnSessionStateChanged(callback);

    public static IDisposable OnOutputDeviceChanged(Action callback) => AudioEventDispatcher.OnOutputDeviceChanged(callback);
    public static IDisposable OnOutputDeviceFailed(Action callback) => AudioEventDispatcher.OnOutputDeviceFailed(callback);

    /// <summary>Whether this runtime supports explicit output-device selection. This reports API support, not permission or availability of a particular device. Browsers require a realtime context supporting AudioContext.setSinkId.</summary>
    public static bool OutputDeviceSelectionSupported => AudioInterop.ReadBool(
        NativeMethods.acacia_audio_output_device_selection_supported(), "Audio output selection capability read failed");

    /// <summary>The fixed mixer format used by DSP samples and PCM taps, including offline rendering; null before a renderer is installed.</summary>
    public static AudioPcmFormat? MixFormat
    {
        get
        {
            FfiAudioPcmFormat value;
            int status = NativeMethods.acacia_audio_get_mix_format((IntPtr)(&value));
            if (status < 0)
                throw new InvalidOperationException(NativeErrors.Describe("Audio mixer format read failed"));
            return status == 0 ? null : new AudioPcmFormat(value.SampleRate, value.Channels);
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
                throw new InvalidOperationException(NativeErrors.Describe("Audio mixer layout read failed"));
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
                throw new InvalidOperationException(NativeErrors.Describe("Audio output format read failed"));
            if (status == 0)
                return null;
            string deviceId = ReadOutputText(NativeMethods.acacia_audio_get_output_device_id);
            string deviceName = ReadOutputText(NativeMethods.acacia_audio_get_output_device_name);
            return new AudioOutputFormat(deviceId, AudioBackends.Decode(value.Backend), deviceName, value.SampleRate, value.Channels, AudioStreamBuffering.FromNative(value.Buffering));
        }
    }

    /// <summary>The last device-switch or automatic-recovery failure; cleared by a new request or successful recovery. Native output loss retries the selected device, then the host default.</summary>
    public static string? OutputError
    {
        get
        {
            string error = ReadOutputText(NativeMethods.acacia_audio_get_output_error);
            return error.Length == 0 ? null : error;
        }
    }

    /// <summary>
    /// Ask for the output to move to <paramref name="deviceId"/>, an <see cref="AudioDeviceInfo.Id"/>, or to the host default
    /// when null. The engine applies it before the next frame and raises <see cref="OnOutputDeviceChanged"/> or
    /// <see cref="OnOutputDeviceFailed"/>; live voices and mixer state survive device changes. Browser selection completes
    /// asynchronously, and rapid pending requests coalesce to the latest target. Permission or device availability can reject a supported request.
    /// </summary>
    public static void SwitchOutputDevice(string? deviceId, AudioBackend? backend = null)
    {
        if (backend.HasValue)
            EnumGuards.ThrowIfUndefined(backend.Value, nameof(backend));
        byte selection = backend.HasValue ? (byte)backend.Value : (byte)255;
        if (deviceId is null)
        {
            AudioInterop.Check(NativeMethods.acacia_audio_switch_output_device(IntPtr.Zero, 0, selection), "Audio output device switch failed");
            return;
        }
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(deviceId, nameof(deviceId));
        fixed (byte* data = bytes)
            AudioInterop.Check(NativeMethods.acacia_audio_switch_output_device((IntPtr)data, bytes.Length, selection), "Audio output device switch failed");
    }

    /// <summary>Opens a named output fed from a bus, post-fader. A failure leaves the main output running. A device without the mix rate is refused.</summary>
    public static void OpenSecondaryOutput(string name, string bus, string? deviceId = null, AudioBackend? backend = null, float volumeDb = 0f)
    {
        if (backend.HasValue)
            EnumGuards.ThrowIfUndefined(backend.Value, nameof(backend));
        byte selection = backend.HasValue ? (byte)backend.Value : (byte)255;
        byte[] nameBytes = RuntimeReferenceGuards.GetUtf8Bytes(name, nameof(name));
        byte[] busBytes = RuntimeReferenceGuards.GetUtf8Bytes(bus, nameof(bus));
        byte[] deviceBytes = deviceId is null ? [] : RuntimeReferenceGuards.GetUtf8Bytes(deviceId, nameof(deviceId));
        fixed (byte* nameData = nameBytes, busData = busBytes, deviceData = deviceBytes)
            AudioInterop.Check(NativeMethods.acacia_audio_output_open_secondary((IntPtr)nameData, nameBytes.Length, (IntPtr)busData, busBytes.Length, (IntPtr)deviceData, deviceBytes.Length, selection, volumeDb), "Audio secondary output open failed");
    }

    /// <summary>Stops and forgets a secondary output. Throws when no secondary output has this name.</summary>
    public static void CloseSecondaryOutput(string name)
    {
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(name, nameof(name));
        fixed (byte* data = bytes)
            AudioInterop.Check(NativeMethods.acacia_audio_output_close_secondary((IntPtr)data, bytes.Length), "Audio secondary output close failed");
    }

    /// <summary>Moves a secondary output's volume over a short ramp. The bus and the main output are not affected.</summary>
    public static void SetSecondaryOutputVolume(string name, float volumeDb)
    {
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(name, nameof(name));
        fixed (byte* data = bytes)
            AudioInterop.Check(NativeMethods.acacia_audio_output_set_secondary_volume((IntPtr)data, bytes.Length, volumeDb), "Audio secondary output volume failed");
    }

    /// <summary>Moves a device with the post-fader envelope of a bus: each motor runs at the level times its gain, clamped to 0 to 1. A bus and a device each take one row. A meter already on this bus shares its analyzer, whose attack and release then win.</summary>
    public static void StartHapticBus(string bus, uint device, float lowGain = 1f, float highGain = 1f, float attackMs = 10f, float releaseMs = 100f)
    {
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(bus, nameof(bus));
        fixed (byte* data = bytes)
            AudioInterop.Check(NativeMethods.acacia_audio_output_start_haptic((IntPtr)data, bytes.Length, device, lowGain, highGain, attackMs, releaseMs), "Audio haptic bus start failed");
    }

    /// <summary>Stops driving from a bus. The next drive stops the device. Throws when no row drives from this bus.</summary>
    public static void StopHapticBus(string bus)
    {
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(bus, nameof(bus));
        fixed (byte* data = bytes)
            AudioInterop.Check(NativeMethods.acacia_audio_output_stop_haptic((IntPtr)data, bytes.Length), "Audio haptic bus stop failed");
    }

    /// <summary>Ranks positioned voices on exactly this bus by priority and then age. Those over <paramref name="maxObjects"/> fold through the fallback; the rest keep their spatializer. No backend passes objects to the operating system.</summary>
    public static void SetAudioObjects(string bus, uint maxObjects, bool hrtfFallback = false)
    {
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(bus, nameof(bus));
        fixed (byte* data = bytes)
            AudioInterop.Check(NativeMethods.acacia_audio_output_set_objects((IntPtr)data, bytes.Length, maxObjects, hrtfFallback ? (byte)1 : (byte)0), "Audio objects configuration failed");
    }

    /// <summary>Stops ranking audio objects. The next update returns every folded voice to the default spatializer.</summary>
    public static void ClearAudioObjects() =>
        AudioInterop.Check(NativeMethods.acacia_audio_output_clear_objects(), "Audio objects clear failed");

    /// <summary>The voices kept as objects and folded by the last update.</summary>
    public static (uint Objects, uint Folded) AudioObjectCounts
    {
        get
        {
            uint objects, folded;
            AudioInterop.Check(NativeMethods.acacia_audio_output_object_counts((IntPtr)(&objects), (IntPtr)(&folded)), "Audio object counts read failed");
            return (objects, folded);
        }
    }

    private static string ReadOutputText(OutputTextReader reader) =>
        AudioInterop.ReadText(0, (_, buffer, capacity) => reader(buffer, capacity));
}

/// <summary>Soundfields of order 1 to 5, as ACN channels with SN3D normalization.</summary>
public static class AudioSoundfield
{
    /// <summary>Encodes mono at a direction in the Ambisonics axes: X forward, Y left, Z up.</summary>
    public static unsafe AudioChannelMixMatrix EncodingMatrix(byte order, Vector3 direction)
    {
        ArgumentOutOfRangeException.ThrowIfGreaterThan(order, (byte)5);
        ushort channels = (ushort)((order + 1) * (order + 1));
        float[] gains = new float[channels];
        fixed (float* pointer = gains)
            AudioInterop.Check(NativeMethods.acacia_audio_output_soundfield_encoding_matrix(order, direction.X, direction.Y, direction.Z, (IntPtr)pointer, (uint)gains.Length), "Soundfield encoding matrix failed");
        return new(1, channels, gains);
    }

    /// <summary>Decodes to named speakers, with the field actively rotated in the Ambisonics axes. Play a clip of this order by passing the result as its mix matrix.</summary>
    public static unsafe AudioChannelMixMatrix DecodingMatrix(byte order, AudioSpeakerLayout output, Quaternion? rotation = null)
    {
        ArgumentNullException.ThrowIfNull(output);
        ArgumentOutOfRangeException.ThrowIfGreaterThan(order, (byte)5);
        ushort channels = (ushort)((order + 1) * (order + 1));
        Quaternion turn = rotation ?? Quaternion.Identity;
        FfiAudioSpeakerLayout layout = output.ToNative();
        float[] gains = new float[output.Channels * channels];
        fixed (float* pointer = gains)
            AudioInterop.Check(NativeMethods.acacia_audio_output_soundfield_decoding_matrix(order, (IntPtr)(&layout), turn.X, turn.Y, turn.Z, turn.W, (IntPtr)pointer, (uint)gains.Length), "Soundfield decoding matrix failed");
        return new(channels, output.Channels, gains);
    }
}
