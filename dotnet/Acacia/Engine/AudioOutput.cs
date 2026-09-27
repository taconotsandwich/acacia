namespace Acacia.Engine;

/// <summary>The device an open output runs on and the format it delivers; <see cref="DeviceId"/> is empty when the host reports none.</summary>
public readonly record struct AudioOutputFormat(string DeviceId, string DeviceName, uint SampleRate, ushort Channels);

public static unsafe partial class Audio
{
    private delegate int OutputTextReader(IntPtr buffer, int capacity);

    public static IDisposable OnOutputDeviceChanged(Action callback) => AudioEventDispatcher.OnOutputDeviceChanged(callback);
    public static IDisposable OnOutputDeviceFailed(Action callback) => AudioEventDispatcher.OnOutputDeviceFailed(callback);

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
            return new AudioOutputFormat(deviceId, deviceName, value.SampleRate, value.Channels);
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
    /// <see cref="OnOutputDeviceFailed"/>; live voices and mixer state survive device changes. The web has one output and refuses the request.
    /// </summary>
    public static void SwitchOutputDevice(string? deviceId)
    {
        if (deviceId is null)
        {
            AudioInterop.Check(NativeMethods.acacia_audio_switch_output_device(IntPtr.Zero, 0), "Audio output device switch failed");
            return;
        }
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(deviceId, nameof(deviceId));
        fixed (byte* data = bytes)
            AudioInterop.Check(NativeMethods.acacia_audio_switch_output_device((IntPtr)data, bytes.Length), "Audio output device switch failed");
    }

    private static string ReadOutputText(OutputTextReader reader) =>
        AudioInterop.ReadText(0, (_, buffer, capacity) => reader(buffer, capacity));
}
