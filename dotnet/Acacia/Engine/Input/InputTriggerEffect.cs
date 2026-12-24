namespace Acacia.Engine.Input;

/// <summary>
/// How an adaptive trigger pushes back under the finger. Each position is a
/// fraction of the trigger's pull, 0 at rest to 1 fully pulled; strength and
/// amplitude are 0 to 1.
/// </summary>
public abstract record InputTriggerEffect
{
    private InputTriggerEffect() { }

    /// <summary>The trigger pulls freely.</summary>
    public sealed record Off : InputTriggerEffect;

    /// <summary>
    /// The trigger resists with <paramref name="Strength"/> from <paramref name="Start"/> of the pull on.
    /// </summary>
    public sealed record Resistance(float Start, float Strength) : InputTriggerEffect;

    /// <summary>
    /// The trigger resists with <paramref name="Strength"/> from <paramref name="Start"/> to
    /// <paramref name="End"/> of the pull, then gives way, as a gun's trigger breaks.
    /// </summary>
    public sealed record Weapon(float Start, float End, float Strength) : InputTriggerEffect;

    /// <summary>
    /// The trigger vibrates with <paramref name="Amplitude"/> at <paramref name="Frequency"/> hertz
    /// from <paramref name="Start"/> of the pull on.
    /// </summary>
    public sealed record Vibration(float Start, float Amplitude, float Frequency) : InputTriggerEffect;

    internal FfiInputTriggerEffect ToNative() =>
        this switch
        {
            Off => new() { Kind = 0 },
            Resistance resistance => new()
            {
                Kind = 1,
                Start = resistance.Start,
                Strength = resistance.Strength,
            },
            Weapon weapon => new()
            {
                Kind = 2,
                Start = weapon.Start,
                End = weapon.End,
                Strength = weapon.Strength,
            },
            Vibration vibration => new()
            {
                Kind = 3,
                Start = vibration.Start,
                Amplitude = vibration.Amplitude,
                Frequency = vibration.Frequency,
            },
            _ => throw new InvalidOperationException("Unknown trigger effect."),
        };
}
