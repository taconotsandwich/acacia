namespace Acacia.Engine.Audio;

/// <param name="Tick">Ticks from the start of the track.</param>
/// <param name="Kind">What the event holds.</param>
public sealed record MidiFileEvent(ulong Tick, MidiFileEventKind Kind)
{
    internal static MidiFileEvent FromNative(in FfiMidiFileEventInfo info, byte[] bytes) =>
        new(info.Tick, MidiFileEventKind.FromNative(info.Kind, info.Detail, bytes));
}
