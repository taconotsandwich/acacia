namespace Acacia.Engine.Animation;

/// <summary>An animator did not enter or leave its ragdoll.</summary>
public sealed class RagdollTransitionException : InvalidOperationException
{
    /// <summary>Why the call was refused.</summary>
    public RagdollTransitionError Error { get; }

    internal RagdollTransitionException(RagdollTransitionError error, string message)
        : base(message) => Error = error;

    /// <summary>
    /// Throw what a native call failed with. A dead entity, and one without the component, is
    /// <see cref="RagdollTransitionError.MissingAnimator"/>.
    /// </summary>
    internal static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status == StatusCode.Ok)
            return;
        InvalidOperationException failure = AnimationRefusals.Failure(status, message);
        throw failure.GetType() == typeof(InvalidOperationException)
        && status is StatusCode.EntityDead or StatusCode.ComponentNotFound
            ? new RagdollTransitionException(RagdollTransitionError.MissingAnimator, failure.Message)
            : failure;
    }
}
