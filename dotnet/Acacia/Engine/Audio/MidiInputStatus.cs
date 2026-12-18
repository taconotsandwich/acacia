namespace Acacia.Engine.Audio;

public readonly record struct MidiInputStatus(
    MidiDecoderStatus Decoder,
    ulong Dropped,
    uint Buffered,
    ulong BufferedBytes,
    bool Closed,
    bool RuntimeActive,
    bool Connected,
    string? LastError
);
