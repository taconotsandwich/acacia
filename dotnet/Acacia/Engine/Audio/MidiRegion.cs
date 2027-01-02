namespace Acacia.Engine.Audio;

public readonly record struct MidiRegion
{
    public MidiKeyRange Keys { get; init; }
    public MidiKeyRange Velocities { get; init; }
    public int Sample { get; init; }
    public MidiSampleOptions SampleOptions { get; init; }
    public ushort KeyGroup { get; init; }
    public bool SelfNonExclusive { get; init; }
    public MidiArticulation? Articulation { get; init; }

    internal FfiMidiRegion ToNative()
    {
        AudioGuards.RequireParameter(Sample >= 0, "MIDI sample bank", "a region's sample must be at least zero");
        return new()
        {
            Sample = (uint)Sample,
            SampleOptions = SampleOptions.ToNative(),
            KeyGroup = KeyGroup,
            KeyLow = Keys.Low,
            KeyHigh = Keys.High,
            VelocityLow = Velocities.Low,
            VelocityHigh = Velocities.High,
            SelfNonExclusive = SelfNonExclusive ? (byte)1 : (byte)0,
            HasArticulation = Articulation.HasValue ? (byte)1 : (byte)0,
            Articulation = Articulation?.ToNative() ?? default,
        };
    }

    internal static MidiRegion FromNative(FfiMidiRegion value) =>
        new()
        {
            Sample = (int)value.Sample,
            SampleOptions = MidiSampleOptions.FromNative(value.SampleOptions),
            KeyGroup = value.KeyGroup,
            Keys = new(value.KeyLow, value.KeyHigh),
            Velocities = new(value.VelocityLow, value.VelocityHigh),
            SelfNonExclusive = value.SelfNonExclusive != 0,
            Articulation = value.HasArticulation == 0 ? null : MidiArticulation.FromNative(value.Articulation),
        };
}
