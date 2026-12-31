namespace Acacia.Engine.Audio;

public enum MidiFileDivisionKind
{
    TicksPerQuarter,

    /// <summary>Ticks count parts of a video frame, whatever the tempo.</summary>
    TimeCode,
}
