namespace Acacia.Engine.Audio;

public readonly record struct AudioModulationTarget
{
    private AudioModulationTarget(
        AudioModulationTargetKind kind,
        AudioBusId bus = default,
        AudioSendTap tap = AudioSendTap.PostFader,
        int slot = 0,
        AudioEffectKind effect = default,
        int parameter = 0,
        float amount = 0
    ) => (Kind, Bus, Tap, Slot, Effect, Parameter, Amount) = (kind, bus, tap, slot, effect, parameter, amount);

    public AudioModulationTargetKind Kind { get; }
    public AudioBusId Bus { get; }
    public AudioSendTap Tap { get; }
    public int Slot { get; }
    public AudioEffectKind Effect { get; }
    public int Parameter { get; }
    public float Amount { get; }
    public static AudioModulationTarget Volume => default;
    public static AudioModulationTarget PlaybackRate => new(AudioModulationTargetKind.PlaybackRate);

    /// <summary>
    /// Stereo pan or spatial balance in -1..1. The signal advances on mono and multichannel output too.
    /// </summary>
    public static AudioModulationTarget Pan => new(AudioModulationTargetKind.Pan);

    /// <summary>
    /// Scale the signal by Amount in semitones, combine after clock automation and clamp to -24..24. Requires a clip or
    /// PCM stream and retains the pitch processor's analysis window/lookahead.
    /// </summary>
    public static AudioModulationTarget Transposition(float amount = 1)
    {
        AudioGuards.RequireParameter(float.IsFinite(amount), "transposition modulator", "amount must be finite");
        return new(AudioModulationTargetKind.Transposition, amount: amount);
    }

    public static AudioModulationTarget SendLevel(AudioBusId bus, AudioSendTap tap = AudioSendTap.PostFader) =>
        new(AudioModulationTargetKind.SendLevel, bus, tap);

    /// <summary>
    /// Bind the current matching effect, or the first matching installation. Removing or replacing it retires the voice
    /// or bus modulator. Moving, bypassing and impulse reloads preserve the binding.
    /// </summary>
    public static AudioModulationTarget EffectParameter(int slot, AudioEffectKind effect, int parameter, float amount)
    {
        if (!EnumGuards.IsDefined(effect))
            throw new ArgumentOutOfRangeException(nameof(effect));
        AudioGuards.RequireParameter(
            slot is >= 0 and < 8
                && parameter is >= 0 and <= ushort.MaxValue
                && !(effect == AudioEffectKind.Limiter && parameter == 1)
                && !(effect == AudioEffectKind.Custom && parameter >= 64)
                && float.IsFinite(amount),
            "effect modulator",
            "requires slot 0..8, finite amount and a valid parameter index; "
                + "latency-changing lookahead is not modulatable"
        );
        return new(
            AudioModulationTargetKind.EffectParameter,
            slot: slot,
            effect: effect,
            parameter: parameter,
            amount: amount
        );
    }

    internal static AudioModulationTarget FromNative(FfiAudioModulator value) =>
        (AudioModulationTargetKind)value.Target switch
        {
            AudioModulationTargetKind.Volume => Volume,
            AudioModulationTargetKind.PlaybackRate => PlaybackRate,
            AudioModulationTargetKind.Pan => Pan,
            AudioModulationTargetKind.Transposition => Transposition(value.Amount),
            AudioModulationTargetKind.SendLevel when value.TargetPreFader <= 1 => SendLevel(
                new AudioBusId(value.TargetBus),
                value.TargetPreFader == 1 ? AudioSendTap.PreFader : AudioSendTap.PostFader
            ),
            AudioModulationTargetKind.EffectParameter => EffectParameter(
                value.TargetSlot,
                (AudioEffectKind)value.TargetEffect,
                value.TargetParameter,
                value.Amount
            ),
            _ => throw new InvalidOperationException("Invalid native audio modulation target."),
        };
}
