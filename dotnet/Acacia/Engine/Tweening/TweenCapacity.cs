namespace Acacia.Engine.Tweening;

public readonly record struct TweenCapacity(uint Tweens, uint Sequences, uint TimelineNodes,
    uint Callbacks, uint PendingNotifications)
{
    public static TweenCapacity Default => ForRoots(TweenPlugin.DefaultCapacity);

    internal static TweenCapacity ForRoots(uint roots) => new(roots, roots,
        Saturate(roots, 16), Saturate(roots, 4), Saturate(roots, 8));
    private static uint Saturate(uint value, uint factor) => (uint)Math.Min(uint.MaxValue, (ulong)value * factor);
}

public readonly record struct TweenStatistics(uint LiveTweens, uint LiveSequences,
    uint ReservedCallbacks, uint PendingNotifications);

public readonly record struct TweenAdvanceDiagnostic(TweenClock Clock, TweenUpdatePhase Phase,
    TweenError? LastError, ulong ConsecutiveRejections, double DiscardedTime);
