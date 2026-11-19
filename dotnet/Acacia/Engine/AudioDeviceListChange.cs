namespace Acacia.Engine;

public readonly record struct AudioDeviceUpdate(AudioDeviceInfo Previous, AudioDeviceInfo Current);
public readonly record struct AudioDefaultDeviceChange(string? Previous, string? Current);

/// <summary>Immutable native observations before and after a coalesced device-list change.</summary>
public sealed record AudioDeviceListChange(
    ulong PreviousGeneration,
    ulong Generation,
    IReadOnlyList<AudioDeviceInfo> Previous,
    IReadOnlyList<AudioDeviceInfo> Current)
{
    public IReadOnlyList<AudioDeviceInfo> Added => Current
        .Where(entry => !Previous.Any(old => SameDevice(old, entry))).ToArray();

    public IReadOnlyList<AudioDeviceInfo> Removed => Previous
        .Where(entry => !Current.Any(next => SameDevice(next, entry))).ToArray();

    public IReadOnlyList<AudioDeviceUpdate> Updated => Current
        .Join(Previous, entry => (entry.Kind, entry.Id), entry => (entry.Kind, entry.Id),
            (current, previous) => new AudioDeviceUpdate(previous, current))
        .Where(update => update.Previous != update.Current).ToArray();

    /// <summary>Null when unchanged. A null identifier means that observation had no reported default.</summary>
    public AudioDefaultDeviceChange? DefaultChange(AudioDeviceKind kind)
    {
        EnumGuards.ThrowIfUndefined(kind, nameof(kind));
        string? previous = Previous.Where(device => device.Kind == kind && device.IsDefault)
            .Select(device => device.Id).FirstOrDefault();
        string? current = Current.Where(device => device.Kind == kind && device.IsDefault)
            .Select(device => device.Id).FirstOrDefault();
        return previous == current ? null : new AudioDefaultDeviceChange(previous, current);
    }

    private static bool SameDevice(AudioDeviceInfo left, AudioDeviceInfo right) =>
        left.Kind == right.Kind && left.Id == right.Id;
}

public static unsafe partial class AudioDevices
{
    internal static AudioDeviceListChange ReadChange(uint index)
    {
        FfiAudioDeviceListChange value;
        AudioInterop.Check(NativeMethods.acacia_audio_device_change_get(index, (IntPtr)(&value)), "Audio device change read failed");
        return new AudioDeviceListChange(value.PreviousGeneration, value.Generation,
            ReadChangedList(index, 0, value.PreviousCount), ReadChangedList(index, 1, value.CurrentCount));
    }

    private static IReadOnlyList<AudioDeviceInfo> ReadChangedList(uint change, byte side, uint count)
    {
        var devices = new AudioDeviceInfo[checked((int)count)];
        for (uint index = 0; index < count; index++)
        {
            FfiAudioDeviceInfo value;
            AudioInterop.Check(NativeMethods.acacia_audio_device_change_get_device(change, side, index, (IntPtr)(&value)), "Audio device change entry read failed");
            string id = AudioInterop.ReadText(index, (entry, buffer, capacity) =>
                NativeMethods.acacia_audio_device_change_get_device_text(change, side, entry, 0, buffer, capacity));
            string name = AudioInterop.ReadText(index, (entry, buffer, capacity) =>
                NativeMethods.acacia_audio_device_change_get_device_text(change, side, entry, 1, buffer, capacity));
            devices[index] = Decode(value, id, name);
        }
        return Array.AsReadOnly(devices);
    }
}
