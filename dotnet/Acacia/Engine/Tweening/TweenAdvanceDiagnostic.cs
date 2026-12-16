namespace Acacia.Engine.Tweening;

internal readonly record struct TweenAdvanceDiagnostic(
    TweenClock Clock,
    TweenUpdatePhase Phase,
    TweenError? LastError,
    ulong ConsecutiveRejections,
    double DiscardedTime
);
