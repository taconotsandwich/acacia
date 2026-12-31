namespace Acacia.Engine.Audio;

public readonly record struct MidiFileOptions
{
    public MidiFileOptions() { }

    public uint MaxBytes { get; init; } = 67_108_864;
    public uint MaxEvents { get; init; } = 1_048_576;
    public ushort MaxTracks { get; init; } = 1024;

    internal void Validate() =>
        AudioGuards.RequireParameter(
            MaxBytes is >= 14 and <= 67_108_864 && MaxEvents is >= 1 and <= 1_048_576 && MaxTracks != 0,
            "MIDI file",
            "limits require 14..=67108864 bytes, 1..=1048576 events and at least one track"
        );
}
