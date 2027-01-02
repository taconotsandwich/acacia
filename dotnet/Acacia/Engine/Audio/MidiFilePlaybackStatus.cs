namespace Acacia.Engine.Audio;

public readonly record struct MidiFilePlaybackStatus(
    ulong PositionFrame,
    ulong Iteration,
    long Dispatched,
    long Late,
    bool Active,
    bool Paused,
    bool Looping,
    bool Finished,
    bool Stopped
)
{
    internal static MidiFilePlaybackStatus FromNative(FfiMidiFilePlaybackStatus value) =>
        new(
            value.PositionFrame,
            value.Iteration,
            (long)value.Dispatched,
            (long)value.Late,
            (value.Flags & 1) != 0,
            (value.Flags & 2) != 0,
            (value.Flags & 4) != 0,
            (value.Flags & 8) != 0,
            (value.Flags & 16) != 0
        );
}
