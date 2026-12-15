namespace Acacia.Engine;

public sealed record MidiFileTimedEvent(ulong Sample, ushort Track, MidiFileEvent Event);
