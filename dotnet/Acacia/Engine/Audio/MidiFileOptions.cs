namespace Acacia.Engine.Audio;

public readonly record struct MidiFileOptions
{
    private readonly uint? _maxBytes;
    private readonly uint? _maxEvents;
    private readonly ushort? _maxTracks;

    public uint MaxBytes
    {
        get => _maxBytes ?? 67_108_864;
        init => _maxBytes = AudioUnset.Store<uint>(value, 67_108_864);
    }
    public uint MaxEvents
    {
        get => _maxEvents ?? 1_048_576;
        init => _maxEvents = AudioUnset.Store<uint>(value, 1_048_576);
    }
    public ushort MaxTracks
    {
        get => _maxTracks ?? 1024;
        init => _maxTracks = AudioUnset.Store<ushort>(value, 1024);
    }

    internal void Validate() =>
        AudioGuards.RequireParameter(
            MaxBytes is >= 14 and <= 67_108_864 && MaxEvents is >= 1 and <= 1_048_576 && MaxTracks != 0,
            "MIDI file",
            "limits require 14..=67108864 bytes, 1..=1048576 events and at least one track"
        );
}
