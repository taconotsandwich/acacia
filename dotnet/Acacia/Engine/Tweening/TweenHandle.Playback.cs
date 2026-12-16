namespace Acacia.Engine.Tweening;

public readonly partial struct TweenHandle
{
    private TweenId Valid =>
        _id.IsValid ? _id : throw TweenErrors.Create(TweenError.InvalidHandle, "This handle does not name a playback.");

    /// <summary>The live playback's state, or null once it has retired.</summary>
    internal TweenSnapshot? GetSnapshot() =>
        _id.IsValid && TweenNativePlayback.TryRead(_id, out var snapshot) ? TweenSnapshot.FromNative(snapshot) : null;

    public void Cancel() => TweenNativePlayback.Control(Valid, 3);

    public void Seek(double seconds)
    {
        TweenSettings.RequireTime(seconds, nameof(seconds));
        TweenNativePlayback.Control(Valid, 5, seconds);
    }

    public void SetProgress(double progress)
    {
        if (!double.IsFinite(progress) || progress < 0 || progress > 1)
            throw TweenErrors.Create(TweenError.InvalidTime, nameof(progress));
        _ = Valid;
        if (GetSnapshot() is not { } snapshot)
            return;
        if (!double.IsFinite(snapshot.Duration))
            throw TweenErrors.Create(TweenError.InvalidTime, "Infinite playback has no normalized progress.");
        Seek(snapshot.Duration * progress);
    }

    public void SetTimeScale(float scale)
    {
        TweenSettings.RequireTime(scale, nameof(scale));
        TweenNativePlayback.Control(Valid, 6, scale);
    }

    /// <summary>Runs <paramref name="callback"/> when this playback retires. Ignored once it has retired.</summary>
    public TweenHandle OnTerminated(Action<TweenResult> callback)
    {
        var id = Valid;
        ArgumentNullException.ThrowIfNull(callback);
        TweenCallbackRegistry.Observe(id)?.OnTerminated(callback);
        return this;
    }

    /// <summary>
    /// Resolves when this playback retires, or at once to null when it has already
    /// retired, because nothing retained its result.
    /// </summary>
    public ValueTask<TweenResult?> WaitAsync(CancellationToken cancellationToken = default)
    {
        var playback = TweenCallbackRegistry.Observe(Valid);
        return playback is null ? new((TweenResult?)null) : playback.WaitAsync(cancellationToken);
    }
}
