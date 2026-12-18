namespace Acacia.Engine.Audio;

public readonly record struct MidiFileDivision
{
    public ushort Raw { get; }

    internal MidiFileDivision(ushort raw) => Raw = raw;

    public bool IsTimeCode => (Raw & 0x8000) != 0;
    public ushort? TicksPerQuarter => IsTimeCode ? null : Raw;
    public byte? TicksPerFrame => IsTimeCode ? (byte)(Raw & 0xff) : null;
    public MidiFrameRate? FrameRate =>
        !IsTimeCode
            ? null
            : (Raw >> 8) switch
            {
                232 => MidiFrameRate.Fps24,
                231 => MidiFrameRate.Fps25,
                227 => MidiFrameRate.DropFrame30,
                226 => MidiFrameRate.Fps30,
                _ => throw new InvalidOperationException("Invalid MIDI time-code division."),
            };
}
