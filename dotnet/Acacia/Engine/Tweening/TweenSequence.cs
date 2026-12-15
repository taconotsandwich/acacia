namespace Acacia.Engine.Tweening;

/// <summary>A convenience builder over immutable clips and the native playback handle.</summary>
public sealed class TweenSequence : IDisposable
{
    private TweenClip _clip = TweenClip.Sequence();
    private TweenHandle? _playback;
    private bool _started;
    private bool _disposed;

    private TweenSequence() { }

    public static TweenSequence Create() => new();

    public TweenSequence Append(TweenClip child)
    {
        RequireEditable();
        _clip = _clip.Append(child);
        return this;
    }

    public TweenSequence Join(TweenClip child)
    {
        RequireEditable();
        _clip = _clip.Join(child);
        return this;
    }

    public TweenSequence Insert(double atSeconds, TweenClip child)
    {
        RequireEditable();
        _clip = _clip.Insert(atSeconds, child);
        return this;
    }

    public TweenSequence AppendInterval(double seconds) => Append(TweenClip.Delay(seconds));

    public TweenSequence AppendCallback(Action callback) => Append(TweenClip.Callback(callback));

    public TweenSequence InsertCallback(double atSeconds, Action callback) =>
        Insert(atSeconds, TweenClip.Callback(callback));

    public TweenSequence With(TweenSettings settings)
    {
        RequireEditable();
        _clip = _clip.With(settings);
        return this;
    }

    public TweenClip ToClip()
    {
        ObjectDisposedException.ThrowIf(_disposed, this);
        return _clip;
    }

    public TweenHandle Play() => Play(new TweenBindings());

    public TweenHandle Play(TweenBindings bindings)
    {
        ObjectDisposedException.ThrowIf(_disposed, this);
        if (_playback is { IsActive: true })
            throw TweenErrors.Create(TweenError.InvalidComposition, "The sequence is already playing.");
        var playback = _clip.Play(bindings);
        _playback = playback;
        _started = true;
        return playback;
    }

    public ValueTask<TweenResult?> PlayAsync(CancellationToken cancellationToken = default) =>
        Play().WaitAsync(cancellationToken);

    public ValueTask<TweenResult?> PlayAsync(TweenBindings bindings, CancellationToken cancellationToken = default) =>
        Play(bindings).WaitAsync(cancellationToken);

    public void Kill() => _playback?.Kill();

    public void Dispose()
    {
        if (_disposed)
            return;
        Kill();
        _disposed = true;
    }

    private void RequireEditable()
    {
        ObjectDisposedException.ThrowIf(_disposed, this);
        if (_started)
            throw TweenErrors.Create(
                TweenError.InvalidComposition,
                "A sequence builder is frozen after its first successful Play."
            );
    }
}
