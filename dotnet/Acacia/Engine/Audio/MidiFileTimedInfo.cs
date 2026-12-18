namespace Acacia.Engine.Audio;

public readonly record struct MidiFileTimedInfo(ulong Sample, ushort Track, MidiFileEventInfo Event)
{
    internal static MidiFileTimedInfo FromNative(FfiMidiFileTimedInfo value) =>
        new(value.Sample, value.Track, MidiFileEventInfo.FromNative(value.Event));
}
