namespace Acacia.Engine.Audio;

/// <summary>
/// What a modulator moves. Effect parameters and transposition scale the signal by their amount before combining it
/// with the underlying value. Other targets use the signal directly.
/// </summary>
public abstract record AudioModulationTarget
{
    private AudioModulationTarget() { }

    public sealed record Volume : AudioModulationTarget;

    public sealed record PlaybackRate : AudioModulationTarget;

    /// <summary>
    /// Binds the current matching effect, or the first matching installation. Removing or replacing it retires the
    /// voice or bus modulator. Moving, bypassing and impulse reloads preserve the binding. A parameter that changes
    /// latency is refused.
    /// </summary>
    public sealed record EffectParameter(int Slot, AudioEffectParameterId Parameter, float Amount)
        : AudioModulationTarget;

    /// <summary>
    /// Multiplies an existing route's base level. The phase continues while the route is absent or solo-muted.
    /// </summary>
    public sealed record SendLevel(AudioBusId Bus, AudioSendTap Tap = AudioSendTap.PostFader) : AudioModulationTarget;

    /// <summary>
    /// Stereo pan or spatial balance in -1..1. The signal advances on mono and multichannel output too.
    /// </summary>
    public sealed record Pan : AudioModulationTarget;

    /// <summary>
    /// Scales the signal by <paramref name="Amount"/> in semitones, combines after clock automation and clamps to
    /// -24..24. Requires a clip or PCM stream and retains the pitch processor's analysis window and lookahead.
    /// </summary>
    public sealed record Transposition(float Amount) : AudioModulationTarget;

    /// <summary>Whether a signal below zero is meaningful whatever it combines by.</summary>
    internal bool Signed => this is EffectParameter or Pan or Transposition;

    internal void WriteTo(ref FfiAudioModulator value)
    {
        switch (this)
        {
            case Volume:
                value.Target = 0;
                break;
            case PlaybackRate:
                value.Target = 1;
                break;
            case SendLevel send:
                value.Target = 2;
                value.TargetBus = send.Bus.Value;
                value.TargetPreFader = send.Tap == AudioSendTap.PreFader ? (byte)1 : (byte)0;
                break;
            case EffectParameter effect:
                uint code = effect.Parameter.RequireCode();
                AudioGuards.RequireParameter(
                    effect.Slot is >= 0 and < 8
                        && effect.Parameter != AudioLimiterParam.LookaheadMs
                        && effect.Parameter != AudioMultibandDynamicsParam.LookaheadMs
                        && float.IsFinite(effect.Amount),
                    "effect modulator",
                    "requires slot 0..8, finite amount and a parameter the effect has; "
                        + "latency-changing lookahead is not modulatable"
                );
                value.Target = 3;
                value.TargetSlot = (byte)effect.Slot;
                value.TargetParameter = code;
                value.Amount = effect.Amount;
                break;
            case Pan:
                value.Target = 4;
                break;
            case Transposition transposition:
                AudioGuards.RequireParameter(
                    float.IsFinite(transposition.Amount),
                    "transposition modulator",
                    "amount must be finite"
                );
                value.Target = 5;
                value.Amount = transposition.Amount;
                break;
        }
    }

    internal static AudioModulationTarget FromNative(in FfiAudioModulator value) =>
        value.Target switch
        {
            0 => new Volume(),
            1 => new PlaybackRate(),
            2 when value.TargetPreFader <= 1 => new SendLevel(
                new AudioBusId(value.TargetBus),
                value.TargetPreFader == 1 ? AudioSendTap.PreFader : AudioSendTap.PostFader
            ),
            3 => new EffectParameter(
                value.TargetSlot,
                AudioEffectParameterId.FromCode(value.TargetParameter),
                value.Amount
            ),
            4 => new Pan(),
            5 => new Transposition(value.Amount),
            _ => throw new InvalidOperationException("Invalid native audio modulation target."),
        };
}
