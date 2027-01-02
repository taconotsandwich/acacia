namespace Acacia.Engine.Animation;

/// <summary>An animation checkpoint could not be captured, polled or restored.</summary>
public sealed class AnimationCheckpointException : InvalidOperationException
{
    /// <summary>Why the call was refused.</summary>
    public AnimationCheckpointError Error { get; }

    internal AnimationCheckpointException(AnimationCheckpointError error, string message)
        : base(message) => Error = error;

    /// <summary>
    /// Throw what a native call failed with. A dead entity, and one without the component, is
    /// <see cref="AnimationCheckpointError.MissingAnimator"/>.
    /// </summary>
    internal static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status == StatusCode.Ok)
            return;
        InvalidOperationException failure = AnimationRefusals.Failure(status, message);
        throw failure.GetType() == typeof(InvalidOperationException)
        && status is StatusCode.EntityDead or StatusCode.ComponentNotFound
            ? new AnimationCheckpointException(AnimationCheckpointError.MissingAnimator, failure.Message)
            : failure;
    }
}
