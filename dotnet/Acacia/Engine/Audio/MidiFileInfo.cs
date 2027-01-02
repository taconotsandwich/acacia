namespace Acacia.Engine.Audio;

public readonly record struct MidiFileInfo(
    MidiFileFormat Format,
    MidiFileDivision Division,
    ushort TrackCount,
    ushort SequenceCount
)
{
    internal static MidiFileInfo FromNative(FfiMidiFileInfo value) =>
        new((MidiFileFormat)value.Format, MidiFileDivision.FromNative(value.Division), value.Tracks, value.Sequences);
}
