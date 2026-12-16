namespace Acacia.Engine.Tweening;

public readonly record struct TweenDispatchReport(
    uint Invoked,
    uint Released,
    IReadOnlyList<TweenCallbackFailure> Failures
);
