namespace Acacia.Engine.Tweening;

/// <summary>A tween call was refused and changed nothing.</summary>
public sealed class TweenException : InvalidOperationException
{
    /// <summary>Why the call was refused.</summary>
    public TweenError Error { get; }

    internal TweenException(TweenError error, string? message = null)
        : base(message ?? error.ToString()) => Error = error;
}
