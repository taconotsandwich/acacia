namespace Acacia.Engine.Tweening;

public readonly partial struct TweenHandle
{
    private TweenPlayback Playback => _playback ?? throw TweenErrors.Create(TweenError.InvalidHandle, "This handle has no retained playback.");

    public TweenSnapshot? GetSnapshot() => _playback?.Snapshot();

    public void Cancel() => Playback.Lease.Control(3);

    public void Seek(double seconds)
    {
        TweenSettings.RequireTime(seconds, nameof(seconds));
        Playback.Lease.Control(5, seconds);
    }

    public void SetProgress(double progress)
    {
        if (!double.IsFinite(progress) || progress < 0 || progress > 1)
            throw TweenErrors.Create(TweenError.InvalidTime, nameof(progress));
        double duration = Playback.Snapshot().Duration;
        if (!double.IsFinite(duration)) throw TweenErrors.Create(TweenError.InvalidTime, "Infinite playback has no normalized progress.");
        Seek(duration * progress);
    }

    public void SetTimeScale(float scale)
    {
        TweenSettings.RequireTime(scale, nameof(scale));
        Playback.Lease.Control(6, scale);
    }

    public TweenHandle OnTerminated(Action<TweenResult> callback)
    {
        Playback.OnTerminated(callback);
        return this;
    }

    public ValueTask<TweenResult> WaitAsync(CancellationToken cancellationToken = default) => Playback.WaitAsync(cancellationToken);
}
