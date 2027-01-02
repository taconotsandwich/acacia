namespace Acacia.Engine.Animation;

/// <summary>An animator was not bound to a graph and keeps the one it had.</summary>
public sealed class GraphInstanceException : InvalidOperationException
{
    /// <summary>Why the call was refused.</summary>
    public GraphInstanceError Error { get; }

    internal GraphInstanceException(GraphInstanceError error, string message)
        : base(message) => Error = error;

    /// <summary>
    /// Throw what a native call failed with. A dead entity, and one without the component, is
    /// <see cref="GraphInstanceError.MissingAnimator"/>.
    /// </summary>
    internal static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status == StatusCode.Ok)
            return;
        InvalidOperationException failure = AnimationRefusals.Failure(status, message);
        throw failure.GetType() == typeof(InvalidOperationException)
        && status is StatusCode.EntityDead or StatusCode.ComponentNotFound
            ? new GraphInstanceException(GraphInstanceError.MissingAnimator, failure.Message)
            : failure;
    }
}
