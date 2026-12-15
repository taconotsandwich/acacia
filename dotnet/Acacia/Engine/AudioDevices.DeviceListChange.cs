namespace Acacia.Engine;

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
