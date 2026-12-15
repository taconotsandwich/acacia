namespace Acacia.Engine.Tweening;

/// <summary>
/// Identity and controls for one playback of any clip. A handle holds no playback
/// state: queries read the live playback and report nothing once it has retired.
/// To learn how a playback ended, call <see cref="WaitAsync"/> or register an
/// observer while it is live. Queries and first observation need the world, so
/// they throw on a thread without it.
/// </summary>
public readonly partial struct TweenHandle : IEquatable<TweenHandle>
{
    private readonly TweenId _id;

    internal TweenHandle(TweenId id) => _id = id;

    public static TweenHandle Invalid => default;
    public TweenId Id => _id;
    public bool IsActive =>
        _id.IsValid && TweenNativePlayback.TryRead(_id, out var snapshot) && snapshot.Outcome == byte.MaxValue;

    /// <summary>Runs <paramref name="callback"/> if this playback completes. Ignored once it has retired.</summary>
    public TweenHandle OnComplete(Action callback)
    {
        var id = Valid;
        ArgumentNullException.ThrowIfNull(callback);
        TweenCallbackRegistry.Observe(id)?.OnComplete(callback);
        return this;
    }

    public void Pause() => TweenNativePlayback.Control(Valid, 0);

    public void Resume() => TweenNativePlayback.Control(Valid, 1);

    public void Kill() => TweenNativePlayback.Control(Valid, 2);

    public void Complete() => TweenNativePlayback.Control(Valid, 4);

    public bool Equals(TweenHandle other) => _id == other._id;

    public override bool Equals(object? obj) => obj is TweenHandle handle && Equals(handle);

    public override int GetHashCode() => _id.GetHashCode();

    public static bool operator ==(TweenHandle a, TweenHandle b) => a.Equals(b);

    public static bool operator !=(TweenHandle a, TweenHandle b) => !a.Equals(b);
}
