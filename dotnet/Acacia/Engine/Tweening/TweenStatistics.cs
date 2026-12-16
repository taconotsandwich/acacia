namespace Acacia.Engine.Tweening;

internal readonly record struct TweenStatistics(
    uint LiveTweens,
    uint LiveSequences,
    uint ReservedCallbacks,
    uint PendingNotifications
);
