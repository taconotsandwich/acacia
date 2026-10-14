namespace Acacia.Engine.Tweening;

public enum TweenCycleMode : byte { Restart, Yoyo, Rewind, Incremental }
public enum TweenClock : byte { Scaled, Unscaled, Manual }
public enum TweenUpdatePhase : byte { Update, FixedUpdate, LateUpdate }
public enum TweenConflictPolicy : byte { Replace, Reject, Coexist }

public sealed record TweenSettings
{
    public static TweenSettings Default { get; } = new();
    public Ease Ease { get; init; } = Ease.Linear;
    /// <summary>Directional legs for every cycle mode; zero means infinite.</summary>
    public ulong Cycles { get; init; } = 1;
    public TweenCycleMode CycleMode { get; init; }
    public double Delay { get; init; }
    public double TimeScale { get; init; } = 1;
    public TweenClock Clock { get; init; }
    public TweenUpdatePhase UpdatePhase { get; init; }
    public TweenConflictPolicy Conflict { get; init; }

    internal void Validate(double duration)
    {
        RequireTime(Delay, nameof(Delay));
        RequireTime(TimeScale, nameof(TimeScale));
        TweenGuards.RequireEase(Ease, nameof(Ease));
        EnumGuards.ThrowIfUndefined(CycleMode, nameof(CycleMode));
        EnumGuards.ThrowIfUndefined(Clock, nameof(Clock));
        EnumGuards.ThrowIfUndefined(UpdatePhase, nameof(UpdatePhase));
        EnumGuards.ThrowIfUndefined(Conflict, nameof(Conflict));
        if (double.IsNaN(duration) || duration < 0 || (duration == 0 && Cycles == 0))
            throw new ArgumentOutOfRangeException(nameof(duration), "Infinite repetition requires positive duration.");
        if (double.IsFinite(duration) && Cycles != 0)
        {
            double total = Delay + duration * Cycles;
            if (!double.IsFinite(total) || TimeScale != 0 && !double.IsFinite(total / TimeScale))
                throw new ArgumentOutOfRangeException(nameof(duration), "The total playback duration overflows.");
        }
    }

    internal double TotalDuration(double duration) => Cycles == 0 || TimeScale == 0
        ? double.PositiveInfinity : (Delay + duration * Cycles) / TimeScale;

    internal static void RequireTime(double value, string name)
    {
        if (!double.IsFinite(value) || value < 0)
            throw new ArgumentOutOfRangeException(name, value, "Time must be finite and nonnegative.");
    }
}
