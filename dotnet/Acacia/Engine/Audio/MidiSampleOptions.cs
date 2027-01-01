namespace Acacia.Engine.Audio;

public readonly record struct MidiSampleOptions
{
    private readonly byte? _rootKey;

    public byte RootKey
    {
        get => _rootKey ?? 60;
        init => _rootKey = AudioUnset.Store<byte>(value, 60);
    }
    public float FineTuneCents { get; init; }
    public float GainDb { get; init; }
    public MidiSampleLoop? LoopRegion { get; init; }

    internal FfiMidiSampleOptions ToNative() =>
        new()
        {
            RootKey = RootKey,
            FineTuneCents = FineTuneCents,
            GainDb = GainDb,
            Looping = LoopRegion.HasValue ? (byte)1 : (byte)0,
            LoopStart = LoopRegion?.StartFrame ?? 0,
            LoopLength = LoopRegion?.LengthFrames ?? 0,
        };

    internal static MidiSampleOptions FromNative(FfiMidiSampleOptions value) =>
        new()
        {
            RootKey = value.RootKey,
            FineTuneCents = value.FineTuneCents,
            GainDb = value.GainDb,
            LoopRegion = value.Looping == 0 ? null : new(value.LoopStart, value.LoopLength),
        };
}
