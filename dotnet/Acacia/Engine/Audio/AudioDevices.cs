namespace Acacia.Engine.Audio;

/// <summary>
/// The input and output devices the host reports; the list starts empty until <see cref="Refresh"/> or
/// <see cref="Watch"/> fills it.
/// </summary>
public static unsafe partial class AudioDevices
{
    public static IDisposable OnListChanged(Action<AudioDeviceListChange> callback) =>
        AudioEventDispatcher.OnDeviceListChanged(callback);

    /// <summary>Every known device in host order.</summary>
    public static IReadOnlyList<AudioDeviceInfo> List()
    {
        int count = NativeMethods.acacia_audio_devices_count();
        if (count < 0)
            throw new InvalidOperationException(NativeErrors.Describe("Audio device enumeration failed"));
        var devices = new AudioDeviceInfo[count];
        for (uint index = 0; index < count; index++)
            devices[index] = Read(index);
        return devices;
    }

    public static IReadOnlyList<AudioDeviceInfo> Inputs() => OfKind(AudioDeviceKind.Input);

    public static IReadOnlyList<AudioDeviceInfo> Outputs() => OfKind(AudioDeviceKind.Output);

    /// <summary>The input the host routes capture to by default, if the list has one.</summary>
    public static AudioDeviceInfo? DefaultInput => Default(AudioDeviceKind.Input);

    /// <summary>The output the host routes playback to by default, if the list has one.</summary>
    public static AudioDeviceInfo? DefaultOutput => Default(AudioDeviceKind.Output);

    /// <summary>The device of <paramref name="kind"/> with this id, if the list has it.</summary>
    public static AudioDeviceInfo? Find(AudioDeviceKind kind, string id)
    {
        EnumGuards.ThrowIfUndefined(kind, nameof(kind));
        RuntimeReferenceGuards.RequireName(id, nameof(id));
        foreach (AudioDeviceInfo device in List())
        {
            if (device.Kind == kind && device.Id == id)
                return device;
        }
        return null;
    }

    /// <summary>Moves every time the list changes.</summary>
    public static ulong Generation
    {
        get
        {
            ulong value;
            AudioInterop.Check(
                NativeMethods.acacia_audio_devices_get_generation((IntPtr)(&value)),
                "Audio device generation read failed"
            );
            return value;
        }
    }

    /// <summary>
    /// Ask the host for the list now; native hosts answer before this returns, the browser once the list lands.
    /// </summary>
    public static void Refresh() =>
        AudioInterop.Check(NativeMethods.acacia_audio_devices_refresh(), "Audio device refresh failed");

    /// <summary>
    /// Keep the list current. Apple/Windows/Android notifications wake enumeration immediately; native hosts also poll
    /// every <paramref name="interval"/> as fallback. Calling again restarts the watcher.
    /// </summary>
    public static void Watch(TimeSpan interval)
    {
        double milliseconds = Math.Round(interval.TotalMilliseconds);
        if (milliseconds < 1.0)
            throw new ArgumentOutOfRangeException(
                nameof(interval),
                interval,
                "interval must be at least one millisecond."
            );
        if (milliseconds > uint.MaxValue)
            throw new ArgumentOutOfRangeException(
                nameof(interval),
                interval,
                "interval is too large to encode as milliseconds."
            );
        AudioInterop.Check(NativeMethods.acacia_audio_devices_watch((uint)milliseconds), "Audio device watch failed");
    }

    public static void Unwatch() =>
        AudioInterop.Check(NativeMethods.acacia_audio_devices_unwatch(), "Audio device unwatch failed");

    public static bool IsWatching =>
        AudioInterop.ReadBool(NativeMethods.acacia_audio_devices_is_watching(), "Audio device watch status failed");

    private static AudioDeviceInfo Read(uint index)
    {
        FfiAudioDeviceInfo value;
        AudioInterop.Check(NativeMethods.acacia_audio_devices_get(index, (IntPtr)(&value)), "Audio device read failed");
        string id = AudioInterop.ReadText(index, NativeMethods.acacia_audio_devices_get_id);
        string name = AudioInterop.ReadText(index, NativeMethods.acacia_audio_devices_get_name);
        return Decode(value, id, name);
    }

    private static AudioDeviceInfo Decode(FfiAudioDeviceInfo value, string id, string name) =>
        DecodeDeviceInfo(value.Kind, value.IsDefault, value.Backend, value.Channels, value.SampleRate, id, name);

    internal static AudioDeviceInfo DecodeDeviceInfo(
        byte kindValue,
        byte isDefaultValue,
        byte backendValue,
        ushort channels,
        uint sampleRate,
        string id,
        string name
    )
    {
        var kind = (AudioDeviceKind)kindValue;
        if (!EnumGuards.IsDefined(kind))
            throw new InvalidOperationException($"Unknown native audio device kind {kindValue}.");
        return new AudioDeviceInfo(
            id,
            AudioBackends.Decode(backendValue),
            name,
            kind,
            AudioGuards.ReadBoolByte(isDefaultValue, nameof(AudioDeviceInfo.IsDefault)),
            channels == 0 ? null : channels,
            sampleRate == 0 ? null : sampleRate
        );
    }

    private static IReadOnlyList<AudioDeviceInfo> OfKind(AudioDeviceKind kind)
    {
        var devices = new List<AudioDeviceInfo>();
        foreach (AudioDeviceInfo device in List())
        {
            if (device.Kind == kind)
                devices.Add(device);
        }
        return devices;
    }

    private static AudioDeviceInfo? Default(AudioDeviceKind kind)
    {
        foreach (AudioDeviceInfo device in List())
        {
            if (device.Kind == kind && device.IsDefault)
                return device;
        }
        return null;
    }

    internal static AudioDeviceListChange DecodeListChange(in FfiEngineEvent evt, ReadOnlySpan<byte> payload)
    {
        var reader = new ArenaSpanReader(payload);
        var previous = ReadDeviceList(ref reader, checked((int)evt.U320));
        var current = ReadDeviceList(ref reader, checked((int)evt.U321));
        return new AudioDeviceListChange(evt.U64Aux, evt.SubjectU64, previous, current);
    }

    private static IReadOnlyList<AudioDeviceInfo> ReadDeviceList(ref ArenaSpanReader reader, int count)
    {
        if (count == 0)
            return Array.Empty<AudioDeviceInfo>();
        var devices = new AudioDeviceInfo[count];
        for (int index = 0; index < count; index++)
        {
            byte kind = reader.ReadU8();
            byte isDefault = reader.ReadU8();
            byte backend = reader.ReadU8();
            ushort channels = reader.ReadU16();
            uint sampleRate = reader.ReadU32();
            string id = reader.ReadString();
            string name = reader.ReadString();
            devices[index] = DecodeDeviceInfo(kind, isDefault, backend, channels, sampleRate, id, name);
        }
        return Array.AsReadOnly(devices);
    }
}
