namespace Acacia.Engine.Audio;

public readonly record struct MidiFileDivision
{
    private readonly ushort _raw;

    internal MidiFileDivision(ushort raw) => _raw = raw;

    public MidiFileDivisionKind Kind =>
        (_raw & 0x8000) != 0 ? MidiFileDivisionKind.TimeCode : MidiFileDivisionKind.TicksPerQuarter;

    /// <summary>Null for a time-code division.</summary>
    public ushort? TicksPerQuarter => Kind == MidiFileDivisionKind.TimeCode ? null : _raw;

    /// <summary>Null unless the division is a time code.</summary>
    public byte? TicksPerFrame => Kind == MidiFileDivisionKind.TimeCode ? (byte)(_raw & 0xff) : null;

    /// <summary>Null unless the division is a time code.</summary>
    public MidiFrameRate? FrameRate =>
        Kind != MidiFileDivisionKind.TimeCode
            ? null
            : (_raw >> 8) switch
            {
                232 => MidiFrameRate.Fps24,
                231 => MidiFrameRate.Fps25,
                227 => MidiFrameRate.DropFrame30,
                226 => MidiFrameRate.Fps30,
                _ => throw new InvalidOperationException("Invalid MIDI time-code division."),
            };
}
