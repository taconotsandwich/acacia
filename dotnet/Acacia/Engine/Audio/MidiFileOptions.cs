namespace Acacia.Engine.Audio;

public readonly record struct MidiFileOptions
{
    private readonly int? _maxBytes;
    private readonly int? _maxEvents;
    private readonly int? _maxTracks;

    public int MaxBytes
    {
        get => _maxBytes ?? 67_108_864;
        init => _maxBytes = Unset.Store<int>(value, 67_108_864);
    }
    public int MaxEvents
    {
        get => _maxEvents ?? 1_048_576;
        init => _maxEvents = Unset.Store<int>(value, 1_048_576);
    }
    public int MaxTracks
    {
        get => _maxTracks ?? 1024;
        init => _maxTracks = Unset.Store<int>(value, 1024);
    }

    internal void Validate() =>
        AudioGuards.RequireParameter(
            MaxBytes is >= 14 and <= 67_108_864
                && MaxEvents is >= 1 and <= 1_048_576
                && MaxTracks is >= 1 and <= ushort.MaxValue,
            "MIDI file",
            "limits require 14..=67108864 bytes, 1..=1048576 events and 1..=65535 tracks"
        );
}
