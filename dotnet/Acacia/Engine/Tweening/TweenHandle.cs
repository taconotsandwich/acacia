namespace Acacia.Engine.Tweening;

/// <summary>Retained identity and controls for one playback of any clip.</summary>
public readonly partial struct TweenHandle : IEquatable<TweenHandle>
{
    private readonly TweenPlayback? _playback;
    internal TweenHandle(TweenPlayback playback) => _playback = playback;
    public static TweenHandle Invalid => default;
    public TweenId Id => _playback?.Id ?? TweenId.Invalid;
    public bool IsActive => _playback is not null && _playback.Snapshot().Result is null;

    public TweenHandle OnComplete(Action callback)
    {
        Playback.OnComplete(callback);
        return this;
    }
    public void Pause() => Playback.Lease.Control(0);
    public void Resume() => Playback.Lease.Control(1);
    public void Kill() => Playback.Lease.Control(2);
    public void Complete() => Playback.Lease.Control(4);

    public bool Equals(TweenHandle other) => ReferenceEquals(_playback, other._playback);
    public override bool Equals(object? obj) => obj is TweenHandle handle && Equals(handle);
    public override int GetHashCode() => _playback?.GetHashCode() ?? 0;
    public static bool operator ==(TweenHandle a, TweenHandle b) => a.Equals(b);
    public static bool operator !=(TweenHandle a, TweenHandle b) => !a.Equals(b);
}
