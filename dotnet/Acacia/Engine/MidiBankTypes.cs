namespace Acacia.Engine;

public readonly record struct MidiBankOptions
{
    public MidiBankOptions() { }
    public uint MaxFileBytes { get; init; } = 67_108_864;
    public uint MaxDecodedBytes { get; init; } = 268_435_456;
    public uint MaxSamples { get; init; } = 4096;
    public uint MaxInstruments { get; init; } = 4096;
    public uint MaxRegions { get; init; } = 65_536;
    public void Validate()
    {
        if (MaxFileBytes is < 12 or > 536_870_912) throw new ArgumentOutOfRangeException(nameof(MaxFileBytes));
        if (MaxDecodedBytes is < 4 or > 536_870_912) throw new ArgumentOutOfRangeException(nameof(MaxDecodedBytes));
        if (MaxSamples is 0 or > 65_536) throw new ArgumentOutOfRangeException(nameof(MaxSamples));
        if (MaxInstruments is 0 or > 16_384) throw new ArgumentOutOfRangeException(nameof(MaxInstruments));
        if (MaxRegions is 0 or > 262_144) throw new ArgumentOutOfRangeException(nameof(MaxRegions));
    }
    internal FfiMidiBankOptions ToNative()
    {
        Validate();
        return new() { MaxFileBytes = MaxFileBytes, MaxDecodedBytes = MaxDecodedBytes,
            MaxSamples = MaxSamples, MaxInstruments = MaxInstruments, MaxRegions = MaxRegions };
    }
}

public readonly record struct MidiBankInfo(ulong DecodedBytes, uint SampleCount, uint InstrumentCount);
public readonly record struct MidiKeyRange(byte Low, byte High)
{
    public MidiKeyRange() : this(0,127) { }
    public bool Contains(byte key) => key >= Low && key <= High;
}
public readonly record struct MidiSampleLoop(ulong StartFrame, ulong LengthFrames);
public readonly record struct MidiSampleOptions
{
    public MidiSampleOptions() { }
    public byte RootKey { get; init; } = 60;
    public float FineTuneCents { get; init; }
    public float GainDb { get; init; }
    public MidiSampleLoop? LoopRegion { get; init; }
    internal FfiMidiSampleOptions ToNative() => new()
    {
        RootKey = RootKey, FineTuneCents = FineTuneCents, GainDb = GainDb,
        Looping = LoopRegion.HasValue ? (byte)1 : (byte)0,
        LoopStart = LoopRegion?.StartFrame ?? 0, LoopLength = LoopRegion?.LengthFrames ?? 0,
    };
    internal static MidiSampleOptions FromNative(FfiMidiSampleOptions value) => new()
    {
        RootKey = value.RootKey, FineTuneCents = value.FineTuneCents, GainDb = value.GainDb,
        LoopRegion = value.Looping == 0 ? null : new(value.LoopStart,value.LoopLength),
    };
}

public readonly record struct MidiRegion
{
    public MidiRegion() { }
    public MidiKeyRange Keys { get; init; } = new();
    public MidiKeyRange Velocities { get; init; } = new();
    public uint Sample { get; init; }
    public MidiSampleOptions SampleOptions { get; init; } = new();
    public ushort KeyGroup { get; init; }
    public bool SelfNonExclusive { get; init; }
    public MidiArticulation? Articulation { get; init; }
    internal FfiMidiRegion ToNative() => new()
    {
        Sample = Sample, SampleOptions = SampleOptions.ToNative(), KeyGroup = KeyGroup,
        KeyLow = Keys.Low, KeyHigh = Keys.High, VelocityLow = Velocities.Low, VelocityHigh = Velocities.High,
        SelfNonExclusive = SelfNonExclusive ? (byte)1 : (byte)0,
        HasArticulation = Articulation.HasValue ? (byte)1 : (byte)0,
        Articulation = Articulation?.ToNative() ?? default,
    };
    internal static MidiRegion FromNative(FfiMidiRegion value) => new()
    {
        Sample = value.Sample, SampleOptions = MidiSampleOptions.FromNative(value.SampleOptions),
        KeyGroup = value.KeyGroup, Keys = new(value.KeyLow,value.KeyHigh), Velocities = new(value.VelocityLow,value.VelocityHigh),
        SelfNonExclusive = value.SelfNonExclusive != 0,
        Articulation = value.HasArticulation == 0 ? null : MidiArticulation.FromNative(value.Articulation),
    };
}

public sealed record MidiInstrument
{
    public ushort Bank { get; init; }
    public byte Program { get; init; }
    public bool Drums { get; init; }
    public string Name { get; init; } = "";
    public IReadOnlyList<MidiRegion> Regions { get; init; } = Array.Empty<MidiRegion>();
    public MidiArticulation Articulation { get; init; } = new();
}
