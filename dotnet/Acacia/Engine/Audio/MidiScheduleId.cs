namespace Acacia.Engine.Audio;

/// <summary>A MIDI message waiting to be sent, to cancel it.</summary>
public readonly record struct MidiScheduleId
{
    internal MidiScheduleId(ulong value) => Value = value;

    internal ulong Value { get; }
}
