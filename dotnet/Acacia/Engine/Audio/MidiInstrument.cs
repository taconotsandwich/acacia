namespace Acacia.Engine.Audio;

public sealed record MidiInstrument
{
    public ushort Bank { get; init; }
    public byte Program { get; init; }
    public bool Drums { get; init; }
    public string Name { get; init; } = "";
    public IReadOnlyList<MidiRegion> Regions { get; init; } = Array.Empty<MidiRegion>();
    public MidiArticulation Articulation { get; init; } = new();
}
