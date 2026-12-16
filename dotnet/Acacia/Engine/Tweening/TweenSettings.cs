using Acacia.Engine.Curves;

namespace Acacia.Engine.Tweening;

public sealed record TweenSettings
{
    public static TweenSettings Default { get; } = new();
    public Ease Ease { get; init; }
    public Curve<float>? Curve { get; init; }
    public TweenRepeat Repeat { get; init; } = TweenRepeat.Once;
    internal ulong Cycles => Repeat.Legs;
    internal TweenCycleMode CycleMode => Repeat.Mode;
    public double Delay { get; init; }
    public double TimeScale { get; init; } = 1;
    public TweenClock Clock { get; init; } = TweenClock.Game;
    public TweenUpdatePhase UpdatePhase { get; init; }
    public TweenConflictPolicy Conflict { get; init; }

    internal void Validate(double duration)
    {
        RequireTime(Delay, nameof(Delay));
        RequireTime(TimeScale, nameof(TimeScale));
        TweenGuards.RequireEase(Ease, nameof(Ease));
        if (Curve is { } curve && !curve.IsNormalized)
            throw TweenErrors.Create(
                TweenError.InvalidValue,
                nameof(Curve),
                "Tween curve must be normalized over [0, 1]."
            );
        TweenErrors.RequireEnum(CycleMode, nameof(CycleMode));
        Clock.Validate(nameof(Clock));
        TweenErrors.RequireEnum(UpdatePhase, nameof(UpdatePhase));
        TweenErrors.RequireEnum(Conflict, nameof(Conflict));
        if (double.IsNaN(duration) || duration < 0 || (duration == 0 && Cycles == 0))
            throw TweenErrors.Create(
                TweenError.InvalidTime,
                nameof(duration),
                "Infinite repetition requires positive duration."
            );
        if (double.IsFinite(duration) && Cycles != 0)
        {
            double total = Delay + duration * Cycles;
            if (!double.IsFinite(total) || TimeScale != 0 && !double.IsFinite(total / TimeScale))
                throw TweenErrors.Create(
                    TweenError.InvalidTime,
                    nameof(duration),
                    "The total playback duration overflows."
                );
        }
    }

    internal double TotalDuration(double duration) =>
        Cycles == 0 || TimeScale == 0 ? double.PositiveInfinity : (Delay + duration * Cycles) / TimeScale;

    internal static void RequireTime(double value, string name)
    {
        if (!double.IsFinite(value) || value < 0)
            throw TweenErrors.Create(TweenError.InvalidTime, name, value, "Time must be finite and nonnegative.");
    }
}
