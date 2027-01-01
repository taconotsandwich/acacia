namespace Acacia.Engine.Audio;

/// <summary>
/// A control signal evaluated once per output sample, combined in ascending slot order after base values and clock
/// automation. Effect parameters and transposition scale the signal by Amount. Each operation saturates to finite float
/// range; the target range is applied after all slots. Voice and bus pause freeze phase; seeking does not reset it.
/// </summary>
public abstract record AudioModulator
{
    private AudioModulator() { }

    /// <summary>
    /// A periodic signal between Min and Max (0..16, or -16..16 for addition, pan, transposition or effect parameters).
    /// Phase is in cycles [0,1); frequency is (0,1000] Hz.
    /// </summary>
    public sealed record Lfo(
        AudioLfoWaveform Waveform,
        float FrequencyHz,
        float Min = 0,
        float Max = 1,
        float Phase = 0
    ) : AudioModulator;

    /// <summary>
    /// Linear envelope with times in seconds and Sustain in [0,1]. KeyOff begins release from the current level; completion
    /// holds zero output without stopping the voice.
    /// </summary>
    public sealed record Ahdsr(float AttackSeconds, float HoldSeconds, float DecaySeconds, float Sustain, float ReleaseSeconds)
        : AudioModulator;

    /// <summary>
    /// Seeded sample-and-hold signal between Min and Max (0..16, or -16..16 for addition, pan, transposition or effect
    /// parameters). RateHz zero selects one value for the slot's lifetime.
    /// </summary>
    public sealed record Random(float Min, float Max, float RateHz = 0, ulong Seed = 0) : AudioModulator;

    /// <summary>
    /// Post-fader bus level with attack/release in seconds and decibel mapping to Min/Max. Inversion maps louder keys
    /// toward Min. Key delay is Audio.ModulationLatencyFrames; missing keys behave as silence.
    /// </summary>
    public sealed record Sidechain(
        AudioBusId KeyBus,
        float FloorDb = -60,
        float CeilingDb = 0,
        float AttackSeconds = 0.01f,
        float ReleaseSeconds = 0.1f,
        float Min = 0,
        float Max = 1,
        bool Inverted = false
    ) : AudioModulator;

    public AudioModulationTarget Target { get; init; } = new AudioModulationTarget.Volume();
    public AudioModulationCombination Combination { get; init; } = AudioModulationCombination.Multiply;

    internal FfiAudioModulator ToNative()
    {
        ArgumentNullException.ThrowIfNull(Target);
        if (!EnumGuards.IsDefined(Combination))
            throw new ArgumentOutOfRangeException(nameof(Combination));
        var value = SourceToNative();
        value.Combination = (byte)Combination;
        Target.WriteTo(ref value);
        return value;
    }

    private FfiAudioModulator SourceToNative()
    {
        switch (this)
        {
            case Lfo lfo:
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
            case Ahdsr envelope:
                Range(envelope.AttackSeconds, 0, 86400);
                Range(envelope.HoldSeconds, 0, 86400);
                Range(envelope.DecaySeconds, 0, 86400);
                Range(envelope.ReleaseSeconds, 0, 86400);
                Range(envelope.Sustain, 0, 1);
                return new FfiAudioModulator
                {
                    Kind = 2,
                    Attack = envelope.AttackSeconds,
                    Hold = envelope.HoldSeconds,
                    Decay = envelope.DecaySeconds,
                    Sustain = envelope.Sustain,
                    Release = envelope.ReleaseSeconds,
                };
            case Sidechain sidechain:
                Range(sidechain.AttackSeconds, 0, 86400);
                Range(sidechain.ReleaseSeconds, 0, 86400);
                Range(sidechain.FloorDb, -120, 24);
                Range(sidechain.CeilingDb, -120, 24);
                Signal(sidechain.FloorDb < sidechain.CeilingDb);
                Bounds(sidechain.Min, sidechain.Max);
                return new FfiAudioModulator
                {
                    Kind = 4,
                    SourceBus = sidechain.KeyBus.Value,
                    Attack = sidechain.AttackSeconds,
                    Release = sidechain.ReleaseSeconds,
                    FloorDb = sidechain.FloorDb,
                    CeilingDb = sidechain.CeilingDb,
                    Min = sidechain.Min,
                    Max = sidechain.Max,
                    SourceInverted = sidechain.Inverted ? (byte)1 : (byte)0,
                };
            case Random random:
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
            1 => new Lfo(
                (AudioLfoWaveform)value.Waveform,
                value.RateHz,
                value.Min,
                value.Max,
                value.Phase
            ),
            2 => new Ahdsr(value.Attack, value.Hold, value.Decay, value.Sustain, value.Release),
            3 => new Random(value.Min, value.Max, value.RateHz, value.Seed),
            4 when value.SourceInverted <= 1 => new Sidechain(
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
                Target = AudioModulationTarget.FromNative(in value),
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
                || Target.Signed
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
