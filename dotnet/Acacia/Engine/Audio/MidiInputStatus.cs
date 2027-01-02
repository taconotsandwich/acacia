namespace Acacia.Engine.Audio;

public readonly record struct MidiInputStatus(
    MidiDecoderStatus Decoder,
    long Dropped,
    int Buffered,
    long BufferedBytes,
    bool Closed,
    bool RuntimeActive,
    bool Connected,
    string? LastError
);
