namespace Acacia.Engine.Audio;

/// <summary>What one tick of a MIDI file lasts.</summary>
public abstract record MidiFileDivision
{
    private MidiFileDivision() { }

    /// <summary>Ticks count parts of a quarter note, so tempo changes move them.</summary>
    public sealed record TicksPerQuarter(ushort Ticks) : MidiFileDivision;

    /// <summary>Ticks count parts of a video frame, whatever the tempo.</summary>
    public sealed record TimeCode(MidiFrameRate FrameRate, byte TicksPerFrame) : MidiFileDivision;

    internal static MidiFileDivision FromNative(ushort raw) =>
        (raw & 0x8000) == 0
            ? new TicksPerQuarter(raw)
            : new TimeCode(
                (raw >> 8) switch
                {
                    232 => MidiFrameRate.Fps24,
                    231 => MidiFrameRate.Fps25,
                    227 => MidiFrameRate.DropFrame30,
                    226 => MidiFrameRate.Fps30,
                    _ => throw new InvalidOperationException("Invalid MIDI time-code division."),
                },
                (byte)(raw & 0xff)
            );
}
