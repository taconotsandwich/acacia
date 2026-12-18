namespace Acacia.Engine.Audio;

public readonly record struct MidiFileEventInfo(ulong Tick, uint ByteCount, MidiFileEventKind Kind, byte Detail)
{
    public bool StartsMessage => Kind == MidiFileEventKind.SystemExclusive && Detail != 0;
    public byte? MetaType => Kind == MidiFileEventKind.Meta ? Detail : null;

    internal static MidiFileEventInfo FromNative(FfiMidiFileEventInfo value) =>
        new(value.Tick, value.ByteCount, (MidiFileEventKind)value.Kind, value.Detail);
}
