namespace Acacia.Engine;

public enum AudioLfoWaveform : byte { Sine, Triangle, Saw, Square }
public enum AudioModulationCombination : byte { Multiply, Add, Replace }
public readonly record struct AudioModulationTarget
{
    private AudioModulationTarget(byte kind, AudioBusId bus = default, bool preFader = false,
        int slot = 0, AudioEffectType effect = default, int parameter = 0, float amount = 0)
        => (Kind, Bus, PreFader, Slot, Effect, Parameter, Amount) = (kind, bus, preFader, slot, effect, parameter, amount);
    internal byte Kind { get; }
    public AudioBusId Bus { get; }
    public bool PreFader { get; }
    public int Slot { get; }
    public AudioEffectType Effect { get; }
    public int Parameter { get; }
    public float Amount { get; }
    public static AudioModulationTarget Volume => default;
    public static AudioModulationTarget PlaybackRate => new(1);
    /// <summary>Stereo pan or spatial balance in -1..1. The signal advances on mono and multichannel output too.</summary>
    public static AudioModulationTarget Pan => new(4);
    /// <summary>Scale the signal by Amount in semitones, combine after clock automation and clamp to -24..24. Requires a clip or PCM stream and retains the pitch processor's analysis window/lookahead.</summary>
    public static AudioModulationTarget Transposition(float amount = 1)
    {
        RuntimeReferenceGuards.RequireFinite(amount, nameof(amount));
        return new(5, amount: amount);
    }
    public static AudioModulationTarget SendLevel(AudioBusId bus, bool preFader = false) => new(2, bus, preFader);
    /// <summary>Bind the current matching effect, or the first matching installation. Removing or replacing it retires the voice or bus modulator. Moving, bypassing and impulse reloads preserve the binding.</summary>
    public static AudioModulationTarget EffectParameter(int slot, AudioEffectType effect, int parameter, float amount)
    {
        AudioModulator.ValidateSlot(slot);
        if (!EnumGuards.IsDefined(effect)) throw new ArgumentOutOfRangeException(nameof(effect));
        if (parameter < 0 || parameter > ushort.MaxValue || (effect == AudioEffectType.Limiter && parameter == 1)
            || (effect == AudioEffectType.Custom && parameter >= 64))
            throw new ArgumentOutOfRangeException(nameof(parameter));
        RuntimeReferenceGuards.RequireFinite(amount, nameof(amount));
        return new(3, slot: slot, effect: effect, parameter: parameter, amount: amount);
    }
    internal static AudioModulationTarget FromNative(FfiAudioModulator value) => value.Target switch {
        0 => Volume,
        1 => PlaybackRate,
        4 => Pan,
        5 => Transposition(value.Amount),
        2 when value.TargetPreFader <= 1 => SendLevel(new AudioBusId(value.TargetBus), value.TargetPreFader == 1),
        3 => EffectParameter(value.TargetSlot, (AudioEffectType)value.TargetEffect, value.TargetParameter, value.Amount),
        _ => throw new InvalidOperationException("Invalid native audio modulation target."),
    };
}

/// <summary>A control signal evaluated once per output sample, combined in ascending slot order after base values and clock automation. Effect parameters and transposition scale the signal by Amount. Each operation saturates to finite float range; the target range is applied after all slots. Voice and bus pause freeze phase; seeking does not reset it.</summary>
public abstract record AudioModulator
{
    private protected AudioModulator() { }
    public AudioModulationTarget Target { get; init; } = AudioModulationTarget.Volume;
    public AudioModulationCombination Combination { get; init; } = AudioModulationCombination.Multiply;

    internal FfiAudioModulator ToNative()
    {
        if (!EnumGuards.IsDefined(Combination)) throw new ArgumentOutOfRangeException(nameof(Combination));
        var value = SourceToNative();
        value.Combination = (byte)Combination;
        value.TargetSlot = (byte)Target.Slot;
        value.TargetEffect = (byte)Target.Effect;
        value.TargetParameter = (ushort)Target.Parameter;
        value.Amount = Target.Amount;
        value.Target = Target.Kind;
        value.TargetBus = Target.Bus.Value;
        value.TargetPreFader = Target.Kind == 2 && Target.PreFader ? (byte)1 : (byte)0;
        return value;
    }

    private FfiAudioModulator SourceToNative()
    {
        switch (this)
        {
            case AudioLfoModulator lfo:
                if (!EnumGuards.IsDefined(lfo.Waveform)) throw new ArgumentOutOfRangeException(nameof(lfo.Waveform));
                Range(lfo.FrequencyHz, 0, 1000, nameof(lfo.FrequencyHz));
                if (lfo.FrequencyHz == 0) throw new ArgumentOutOfRangeException(nameof(lfo.FrequencyHz));
                Range(lfo.Phase, 0, 1, nameof(lfo.Phase));
                if (lfo.Phase == 1) throw new ArgumentOutOfRangeException(nameof(lfo.Phase));
                Bounds(lfo.Min, lfo.Max);
                return new FfiAudioModulator { Kind = 1, Waveform = (byte)lfo.Waveform,
                    RateHz = lfo.FrequencyHz, Phase = lfo.Phase, Min = lfo.Min, Max = lfo.Max };
            case AudioAhdsrModulator envelope:
                Range(envelope.Attack, 0, 86400, nameof(envelope.Attack));
                Range(envelope.Hold, 0, 86400, nameof(envelope.Hold));
                Range(envelope.Decay, 0, 86400, nameof(envelope.Decay));
                Range(envelope.Release, 0, 86400, nameof(envelope.Release));
                Range(envelope.Sustain, 0, 1, nameof(envelope.Sustain));
                return new FfiAudioModulator { Kind = 2, Attack = envelope.Attack,
                    Hold = envelope.Hold, Decay = envelope.Decay, Sustain = envelope.Sustain, Release = envelope.Release };
            case AudioSidechainModulator sidechain:
                Range(sidechain.Attack, 0, 86400, nameof(sidechain.Attack));
                Range(sidechain.Release, 0, 86400, nameof(sidechain.Release));
                Range(sidechain.FloorDb, -120, 24, nameof(sidechain.FloorDb));
                Range(sidechain.CeilingDb, -120, 24, nameof(sidechain.CeilingDb));
                if (sidechain.FloorDb >= sidechain.CeilingDb) throw new ArgumentOutOfRangeException(nameof(sidechain.CeilingDb));
                Bounds(sidechain.Min, sidechain.Max);
                return new FfiAudioModulator { Kind = 4, SourceBus = sidechain.KeyBus.Value,
                    Attack = sidechain.Attack, Release = sidechain.Release, FloorDb = sidechain.FloorDb,
                    CeilingDb = sidechain.CeilingDb, Min = sidechain.Min, Max = sidechain.Max,
                    SourceInverted = sidechain.Inverted ? (byte)1 : (byte)0 };
            case AudioRandomModulator random:
                Range(random.RateHz, 0, 1000, nameof(random.RateHz));
                Bounds(random.Min, random.Max);
                return new FfiAudioModulator { Kind = 3, Min = random.Min, Max = random.Max,
                    RateHz = random.RateHz, Seed = random.Seed };
            default:
                throw new InvalidOperationException("Unknown audio modulator.");
        }
    }

    internal static AudioModulator? FromNative(FfiAudioModulator value)
    {
        AudioModulator? result = value.Kind switch {
            0 => null,
            1 => new AudioLfoModulator((AudioLfoWaveform)value.Waveform, value.RateHz, value.Min, value.Max, value.Phase),
            2 => new AudioAhdsrModulator(value.Attack, value.Hold, value.Decay, value.Sustain, value.Release),
            3 => new AudioRandomModulator(value.Min, value.Max, value.RateHz, value.Seed),
            4 when value.SourceInverted <= 1 => new AudioSidechainModulator(new AudioBusId(value.SourceBus), value.FloorDb,
                value.CeilingDb, value.Attack, value.Release, value.Min, value.Max, value.SourceInverted != 0),
            _ => throw new InvalidOperationException("Invalid native audio modulator."),
        };
        if (result is not null) result = result with { Target = AudioModulationTarget.FromNative(value), Combination = (AudioModulationCombination)value.Combination };
        _ = result?.ToNative();
        return result;
    }

    private void Bounds(float min, float max)
    {
        Range(min, Target.Kind is 3 or 4 or 5 || Combination == AudioModulationCombination.Add ? -16 : 0, 16, nameof(min));
        Range(max, min, 16, nameof(max));
    }

    private static void Range(float value, float min, float max, string name)
    {
        if (!float.IsFinite(value) || value < min || value > max)
            throw new ArgumentOutOfRangeException(name, value, $"Expected a finite value in {min}..{max}.");
    }

    internal static void ValidateSlot(int slot)
    {
        if (slot is < 0 or >= 8) throw new ArgumentOutOfRangeException(nameof(slot));
    }
}

/// <summary>A periodic signal between Min and Max (0..16, or -16..16 for addition, pan, transposition or effect parameters). Phase is in cycles [0,1); frequency is (0,1000] Hz.</summary>
public sealed record AudioLfoModulator(AudioLfoWaveform Waveform, float FrequencyHz, float Min = 0, float Max = 1, float Phase = 0) : AudioModulator;

/// <summary>Linear envelope with times in seconds and Sustain in [0,1]. KeyOff begins release from the current level; completion holds zero output without stopping the voice.</summary>
public sealed record AudioAhdsrModulator(float Attack, float Hold, float Decay, float Sustain, float Release) : AudioModulator;

/// <summary>Seeded sample-and-hold signal between Min and Max (0..16, or -16..16 for addition, pan, transposition or effect parameters). RateHz zero selects one value for the slot's lifetime.</summary>
public sealed record AudioRandomModulator(float Min, float Max, float RateHz = 0, ulong Seed = 0) : AudioModulator;

/// <summary>Post-fader bus level with attack/release in seconds and decibel mapping to Min/Max. Inversion maps louder keys toward Min. Key delay is Audio.ModulationLatencyFrames; missing keys behave as silence.</summary>
public sealed record AudioSidechainModulator(AudioBusId KeyBus, float FloorDb = -60, float CeilingDb = 0,
    float Attack = 0.01f, float Release = 0.1f, float Min = 0, float Max = 1, bool Inverted = false) : AudioModulator;
