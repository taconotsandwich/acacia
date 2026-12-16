namespace Acacia.Engine.Tweening;

public readonly record struct TweenAdvanceDiagnostic(
    TweenClock Clock,
    TweenUpdatePhase Phase,
    TweenError? LastError,
    ulong ConsecutiveRejections,
    double DiscardedTime
);
