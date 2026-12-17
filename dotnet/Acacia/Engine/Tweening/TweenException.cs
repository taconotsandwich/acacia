namespace Acacia.Engine.Tweening;

public sealed class TweenException : Exception
{
    public TweenError Error { get; }

    internal TweenException(TweenError error, string? message = null)
        : base(message ?? error.ToString()) => Error = error;
}
