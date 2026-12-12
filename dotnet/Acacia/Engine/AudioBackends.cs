namespace Acacia.Engine;

public enum AudioBackend : byte
{
    CoreAudio = 0, Wasapi = 1, Alsa = 2, AAudio = 3, WebAudio = 4,
    Asio = 5, Jack = 6, PipeWire = 7, PulseAudio = 8, Phase = 9,
}

/// <summary>Build support and current host availability. Opening a device can still fail because of permissions, server state or device ownership.</summary>
public readonly record struct AudioBackendInfo(
    AudioBackend Backend, bool Compiled, bool Available, bool IsDefault, bool Input, bool Output,
    bool ServerControlsRateAndBuffer, bool SharedDuplexRateAndBuffer, bool ExternalPortRouting);

public static unsafe class AudioBackends
{
    public static string Id(this AudioBackend backend) => backend switch
    {
        AudioBackend.CoreAudio => "coreaudio", AudioBackend.Wasapi => "wasapi",
        AudioBackend.Alsa => "alsa", AudioBackend.AAudio => "aaudio", AudioBackend.WebAudio => "webaudio",
        AudioBackend.Asio => "asio", AudioBackend.Jack => "jack", AudioBackend.PipeWire => "pipewire",
        AudioBackend.PulseAudio => "pulseaudio", AudioBackend.Phase => "phase",
        _ => throw new ArgumentOutOfRangeException(nameof(backend)),
    };

    public static AudioBackend? FromDeviceId(string id)
    {
        ArgumentNullException.ThrowIfNull(id);
        int separator = id.IndexOf(':');
        if (separator <= 0 || separator == id.Length - 1)
            return null;
        foreach (AudioBackend backend in Enum.GetValues<AudioBackend>())
        {
            if (id.AsSpan(0, separator).SequenceEqual(backend.Id().AsSpan()))
                return backend;
        }
        return null;
    }

    public static IReadOnlyList<AudioBackendInfo> List()
    {
        int count = NativeMethods.acacia_audio_backends_list(IntPtr.Zero, 0);
        if (count < 0)
            throw new InvalidOperationException(NativeErrors.Describe("Audio backend count failed"));
        var native = new FfiAudioBackendInfo[count];
        fixed (FfiAudioBackendInfo* data = native)
        {
            if (NativeMethods.acacia_audio_backends_list((IntPtr)data, (uint)count) != count)
                throw new InvalidOperationException(NativeErrors.Describe("Audio backend enumeration failed"));
        }
        var result = new AudioBackendInfo[count];
        for (int index = 0; index < count; index++)
        {
            FfiAudioBackendInfo value = native[index];
            result[index] = new AudioBackendInfo(Decode(value.Backend),
                AudioGuards.ReadBoolByte(value.Compiled, nameof(value.Compiled)),
                AudioGuards.ReadBoolByte(value.Available, nameof(value.Available)),
                AudioGuards.ReadBoolByte(value.IsDefault, nameof(value.IsDefault)),
                AudioGuards.ReadBoolByte(value.Input, nameof(value.Input)),
                AudioGuards.ReadBoolByte(value.Output, nameof(value.Output)),
                AudioGuards.ReadBoolByte(value.ServerControlsRateAndBuffer, nameof(value.ServerControlsRateAndBuffer)),
                AudioGuards.ReadBoolByte(value.SharedDuplexRateAndBuffer, nameof(value.SharedDuplexRateAndBuffer)),
                AudioGuards.ReadBoolByte(value.ExternalPortRouting, nameof(value.ExternalPortRouting)));
        }
        return result;
    }

    internal static AudioBackend Decode(byte value)
    {
        var backend = (AudioBackend)value;
        if (!EnumGuards.IsDefined(backend))
            throw new InvalidOperationException($"Unknown native audio backend {value}.");
        return backend;
    }
}
