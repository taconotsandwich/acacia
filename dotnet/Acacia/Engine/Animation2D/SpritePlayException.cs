namespace Acacia.Engine.Animation2D;

/// <summary>A <see cref="SpriteAnimator"/> refused a call, which changed nothing.</summary>
public sealed class SpritePlayException : InvalidOperationException
{
    /// <summary>Why the call was refused.</summary>
    public SpritePlayError Error { get; }

    internal SpritePlayException(SpritePlayError error, string message)
        : base(message) => Error = error;

    /// <summary>
    /// Throw what a native call failed with. A dead entity, and one without the component, is
    /// <see cref="SpritePlayError.MissingAnimator"/>.
    /// </summary>
    internal static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status == StatusCode.Ok)
            return;
        InvalidOperationException failure = Animation2DInterop.Failure(status, message);
        throw failure.GetType() == typeof(InvalidOperationException)
        && status is StatusCode.EntityDead or StatusCode.ComponentNotFound
            ? new SpritePlayException(SpritePlayError.MissingAnimator, failure.Message)
            : failure;
    }
}
