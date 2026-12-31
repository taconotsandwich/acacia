namespace Acacia.Engine.Audio;

/// <summary>
/// A control signal evaluated once per output sample, combined in ascending slot order after base values and clock
/// automation. Effect parameters and transposition scale the signal by Amount. Each operation saturates to finite float
/// range; the target range is applied after all slots. Voice and bus pause freeze phase; seeking does not reset it.
/// </summary>
public abstract record AudioModulator
{
    private protected AudioModulator() { }

    public AudioModulationTarget Target { get; init; } = AudioModulationTarget.Volume;
    public AudioModulationCombination Combination { get; init; } = AudioModulationCombination.Multiply;

    internal FfiAudioModulator ToNative()
    {
        if (!EnumGuards.IsDefined(Combination))
            throw new ArgumentOutOfRangeException(nameof(Combination));
        var value = SourceToNative();
        value.Combination = (byte)Combination;
        value.TargetSlot = (byte)Target.Slot;
        value.TargetEffect = (byte)Target.Effect;
        value.TargetParameter = (ushort)Target.Parameter;
        value.Amount = Target.Amount;
        value.Target = (byte)Target.Kind;
        value.TargetBus = Target.Bus.Value;
        value.TargetPreFader = Target is { Kind: AudioModulationTargetKind.SendLevel, Tap: AudioSendTap.PreFader }
            ? (byte)1
            : (byte)0;
        return value;
    }

    private FfiAudioModulator SourceToNative()
    {
        switch (this)
        {
            case AudioLfoModulator lfo:
                if (!EnumGuards.IsDefined(lfo.Waveform))
                    throw new ArgumentOutOfRangeException(nameof(lfo.Waveform));
                Signal(lfo.FrequencyHz is > 0 and <= 1000);
                Signal(lfo.Phase is >= 0 and < 1);
                Bounds(lfo.Min, lfo.Max);
                return new FfiAudioModulator
                {
                    Kind = 1,
                    Waveform = (byte)lfo.Waveform,
                    RateHz = lfo.FrequencyHz,
                    Phase = lfo.Phase,
                    Min = lfo.Min,
                    Max = lfo.Max,
                };
            case AudioAhdsrModulator envelope:
                Range(envelope.Attack, 0, 86400);
                Range(envelope.Hold, 0, 86400);
                Range(envelope.Decay, 0, 86400);
                Range(envelope.Release, 0, 86400);
                Range(envelope.Sustain, 0, 1);
                return new FfiAudioModulator
                {
                    Kind = 2,
                    Attack = envelope.Attack,
                    Hold = envelope.Hold,
                    Decay = envelope.Decay,
                    Sustain = envelope.Sustain,
                    Release = envelope.Release,
                };
            case AudioSidechainModulator sidechain:
                Range(sidechain.Attack, 0, 86400);
                Range(sidechain.Release, 0, 86400);
                Range(sidechain.FloorDb, -120, 24);
                Range(sidechain.CeilingDb, -120, 24);
                Signal(sidechain.FloorDb < sidechain.CeilingDb);
                Bounds(sidechain.Min, sidechain.Max);
                return new FfiAudioModulator
                {
                    Kind = 4,
                    SourceBus = sidechain.KeyBus.Value,
                    Attack = sidechain.Attack,
                    Release = sidechain.Release,
                    FloorDb = sidechain.FloorDb,
                    CeilingDb = sidechain.CeilingDb,
                    Min = sidechain.Min,
                    Max = sidechain.Max,
                    SourceInverted = sidechain.Inverted ? (byte)1 : (byte)0,
                };
            case AudioRandomModulator random:
                Range(random.RateHz, 0, 1000);
                Bounds(random.Min, random.Max);
                return new FfiAudioModulator
                {
                    Kind = 3,
                    Min = random.Min,
                    Max = random.Max,
                    RateHz = random.RateHz,
                    Seed = random.Seed,
                };
            default:
                throw new InvalidOperationException("Unknown audio modulator.");
        }
    }

    internal static AudioModulator? FromNative(FfiAudioModulator value)
    {
        AudioModulator? result = value.Kind switch
        {
            0 => null,
            1 => new AudioLfoModulator(
                (AudioLfoWaveform)value.Waveform,
                value.RateHz,
                value.Min,
                value.Max,
                value.Phase
            ),
            2 => new AudioAhdsrModulator(value.Attack, value.Hold, value.Decay, value.Sustain, value.Release),
            3 => new AudioRandomModulator(value.Min, value.Max, value.RateHz, value.Seed),
            4 when value.SourceInverted <= 1 => new AudioSidechainModulator(
                new AudioBusId(value.SourceBus),
                value.FloorDb,
                value.CeilingDb,
                value.Attack,
                value.Release,
                value.Min,
                value.Max,
                value.SourceInverted != 0
            ),
            _ => throw new InvalidOperationException("Invalid native audio modulator."),
        };
        if (result is not null)
            result = result with
            {
                Target = AudioModulationTarget.FromNative(value),
                Combination = (AudioModulationCombination)value.Combination,
            };
        _ = result?.ToNative();
        return result;
    }

    private void Bounds(float min, float max)
    {
        Range(min, -16, 16);
        Range(max, min, 16);
        AudioGuards.RequireParameter(
            min >= 0
                || Target.Kind
                    is AudioModulationTargetKind.EffectParameter
                        or AudioModulationTargetKind.Pan
                        or AudioModulationTargetKind.Transposition
                || Combination == AudioModulationCombination.Add,
            "modulator",
            "volume, playback_rate and send replacement values or multipliers must be non-negative"
        );
    }

    private static void Range(float value, float min, float max) =>
        Signal(float.IsFinite(value) && value >= min && value <= max);

    private static void Signal(bool valid) =>
        AudioGuards.RequireParameter(
            valid,
            "modulator",
            "invalid modulation bounds, frequency, phase or envelope duration/level"
        );

    internal static void ValidateSlot(int slot) =>
        AudioGuards.RequireParameter(slot is >= 0 and < 8, "modulator slot", "must be in 0..8");
}
