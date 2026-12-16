namespace Acacia.Engine.Tweening;

internal readonly record struct TweenDispatchReport(
    uint Invoked,
    uint Released,
    IReadOnlyList<TweenCallbackFailure> Failures
);
