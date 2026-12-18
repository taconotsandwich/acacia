namespace Acacia.Engine.Audio;

public sealed record MidiFileTimedEvent(ulong Sample, ushort Track, MidiFileEvent Event);
