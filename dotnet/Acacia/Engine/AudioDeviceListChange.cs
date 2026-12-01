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

public static partial class AudioDevices
{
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
