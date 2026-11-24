namespace Acacia.Engine.Tweening;

public enum TweenCycleMode : byte { Restart, Yoyo, Rewind, Incremental }
public enum TweenClock : byte { Scaled, Unscaled, Manual }
public enum TweenUpdatePhase : byte { Update, FixedUpdate, LateUpdate, EarlyUpdate }
public enum TweenConflictPolicy : byte { Replace, Reject, Coexist }

/// <summary>Restart/incremental count iterations; yoyo/rewind count round trips.</summary>
public readonly record struct TweenRepeat
{
    private readonly ulong _legs;
    private readonly bool _infinite;
    internal TweenCycleMode Mode { get; }
    internal ulong Legs => _infinite ? 0 : _legs == 0 ? 1 : _legs;
    private TweenRepeat(ulong legs, TweenCycleMode mode, bool infinite = false)
    { _legs = legs == 1 && mode == TweenCycleMode.Restart ? 0 : legs; Mode = mode; _infinite = infinite; }
    public static TweenRepeat Once => default;
    public static TweenRepeat Restart(uint iterations) => Count(iterations, TweenCycleMode.Restart);
    public static TweenRepeat Yoyo(uint roundTrips) => Count(roundTrips, TweenCycleMode.Yoyo);
    public static TweenRepeat Rewind(uint roundTrips) => Count(roundTrips, TweenCycleMode.Rewind);
    public static TweenRepeat Incremental(uint iterations) => Count(iterations, TweenCycleMode.Incremental);
    public static TweenRepeat Forever(TweenCycleMode mode)
    { TweenErrors.RequireEnum(mode, nameof(mode)); return new(0, mode, true); }
    private static TweenRepeat Count(uint count, TweenCycleMode mode)
    {
        if (count == 0) throw TweenErrors.Create(TweenError.InvalidValue, nameof(count), "A finite repeat count must be positive.");
        return new((ulong)count * (mode is TweenCycleMode.Yoyo or TweenCycleMode.Rewind ? 2UL : 1UL), mode);
    }
}

public sealed record TweenSettings
{
    public static TweenSettings Default { get; } = new();
    public TweenEase Ease { get; init; }
    public TweenRepeat Repeat { get; init; } = TweenRepeat.Once;
    internal ulong Cycles => Repeat.Legs;
    internal TweenCycleMode CycleMode => Repeat.Mode;
    public double Delay { get; init; }
    public double TimeScale { get; init; } = 1;
    public TweenClock Clock { get; init; }
    public TweenUpdatePhase UpdatePhase { get; init; }
    public TweenConflictPolicy Conflict { get; init; }

    internal void Validate(double duration)
    {
        RequireTime(Delay, nameof(Delay));
        RequireTime(TimeScale, nameof(TimeScale));
        TweenErrors.RequireEnum(CycleMode, nameof(CycleMode));
        TweenErrors.RequireEnum(Clock, nameof(Clock));
        TweenErrors.RequireEnum(UpdatePhase, nameof(UpdatePhase));
        TweenErrors.RequireEnum(Conflict, nameof(Conflict));
        if (double.IsNaN(duration) || duration < 0 || (duration == 0 && Cycles == 0))
            throw TweenErrors.Create(TweenError.InvalidTime, nameof(duration), "Infinite repetition requires positive duration.");
        if (double.IsFinite(duration) && Cycles != 0)
        {
            double total = Delay + duration * Cycles;
            if (!double.IsFinite(total) || TimeScale != 0 && !double.IsFinite(total / TimeScale))
                throw TweenErrors.Create(TweenError.InvalidTime, nameof(duration), "The total playback duration overflows.");
        }
    }

    internal double TotalDuration(double duration) => Cycles == 0 || TimeScale == 0
        ? double.PositiveInfinity : (Delay + duration * Cycles) / TimeScale;

    internal static void RequireTime(double value, string name)
    {
        if (!double.IsFinite(value) || value < 0)
            throw TweenErrors.Create(TweenError.InvalidTime, name, value, "Time must be finite and nonnegative.");
    }
}
