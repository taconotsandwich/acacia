namespace Acacia.Engine.Tweening;

internal readonly record struct TweenSnapshot(
    TweenId Id,
    TweenPlaybackState State,
    double Elapsed,
    double Duration,
    double Progress,
    double CycleProgress,
    bool IsReversing,
    ulong CompletedCycles,
    double TimeScale,
    TweenResult? Result
)
{
    public double? TotalProgress => double.IsFinite(Duration) ? Progress : null;

    internal static TweenSnapshot FromNative(in FfiTweenSnapshot snapshot)
    {
        var id = new TweenId(snapshot.Session, snapshot.Index, snapshot.Generation);
        TweenResult? result =
            snapshot.Outcome == byte.MaxValue
                ? null
                : new(id, (TweenOutcome)snapshot.Outcome, snapshot.Elapsed, (long)snapshot.CompletedCycles);
        return new(
            id,
            (TweenPlaybackState)snapshot.State,
            snapshot.Elapsed,
            snapshot.Duration,
            snapshot.Progress,
            snapshot.CycleProgress,
            snapshot.IsReversing != 0,
            snapshot.CompletedCycles,
            snapshot.TimeScale,
            result
        );
    }
}
