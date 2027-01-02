namespace Acacia.Engine.Animation2D;

/// <summary>An <see cref="Animator2D"/> refused a call, which changed nothing.</summary>
public sealed class Animator2DException : InvalidOperationException
{
    /// <summary>Why the call was refused.</summary>
    public Animator2DError Error { get; }

    internal Animator2DException(Animator2DError error, string message)
        : base(message) => Error = error;

    /// <summary>
    /// Throw what a native call failed with. A dead entity, and one without the component, is
    /// <see cref="Animator2DError.MissingAnimator"/>.
    /// </summary>
    internal static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status == StatusCode.Ok)
            return;
        InvalidOperationException failure = Animation2DInterop.Failure(status, message);
        throw failure.GetType() == typeof(InvalidOperationException)
        && status is StatusCode.EntityDead or StatusCode.ComponentNotFound
            ? new Animator2DException(Animator2DError.MissingAnimator, failure.Message)
            : failure;
    }
}
