namespace Acacia.Engine.Audio;

public readonly record struct MidiOutputStatus(
    MidiQueueStatus Queue,
    long Sent,
    long Failed,
    bool Closed,
    bool Connected,
    string? LastError
);
