namespace Acacia.Engine.Tweening;

/// <summary>What drives a tween: a clock of <see cref="Time"/>, or explicit advance calls.</summary>
public readonly record struct TweenClock
{
    private readonly bool _manual;
    private readonly ClockId _clock;

    private TweenClock(bool manual, ClockId clock)
    {
        _manual = manual;
        _clock = clock;
    }

    /// <summary>The scaled gameplay clock, <see cref="Engine.ClockId.Game"/>.</summary>
    public static TweenClock Game => default;

    /// <summary>The unscaled real-time clock, <see cref="Engine.ClockId.Real"/>.</summary>
    public static TweenClock Real => new(false, Engine.ClockId.Real);

    /// <summary>Driven only by explicit advance calls.</summary>
    public static TweenClock Manual => new(true, default);

    /// <summary>
    /// The clock <paramref name="clock"/> of <see cref="Time"/>, or <see cref="Manual"/> for the one called
    /// <c>"manual"</c>.
    /// </summary>
    public static TweenClock Named(ClockId clock) => clock.ToString() == "manual" ? Manual : new(false, clock);

    public bool IsManual => _manual;

    /// <summary>The <see cref="Time"/> clock that drives the tween, or <c>null</c> for <see cref="Manual"/>.</summary>
    public ClockId? ClockId => _manual ? null : _clock;

    /// <summary>The number of the clock in the C ABI, where 3 is a clock passed by its name.</summary>
    internal byte NativeKind =>
        (_manual, _clock.IsGame, _clock.IsReal) switch
        {
            (true, _, _) => 2,
            (_, true, _) => 0,
            (_, _, true) => 1,
            _ => 3,
        };
}
