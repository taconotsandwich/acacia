namespace Acacia.Engine.Tweening;

public readonly record struct TweenStatistics(
    uint LiveTweens,
    uint LiveSequences,
    uint ReservedCallbacks,
    uint PendingNotifications
);
