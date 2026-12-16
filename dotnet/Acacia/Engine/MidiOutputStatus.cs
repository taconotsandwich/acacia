namespace Acacia.Engine;

public readonly record struct MidiOutputStatus(
    MidiQueueStatus Queue,
    ulong Sent,
    ulong Failed,
    bool Closed,
    bool Connected,
    string? LastError
);
