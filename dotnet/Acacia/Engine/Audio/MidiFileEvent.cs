namespace Acacia.Engine.Audio;

public sealed class MidiFileEvent
{
    private readonly byte[] _bytes;
    public MidiFileEventInfo Info { get; }

    /// <summary>Ticks from the start of the track.</summary>
    public ulong Tick => Info.Tick;
    public MidiFileEventKind Kind => Info.Kind;
    public ReadOnlySpan<byte> Bytes => _bytes;

    public byte[] ToArray() => (byte[])_bytes.Clone();

    internal MidiFileEvent(MidiFileEventInfo info, byte[] bytes)
    {
        Info = info;
        _bytes = bytes;
    }
}
