namespace Acacia.Engine.Animation;

/// <summary>A montage did not jump to a section and plays on as before.</summary>
public sealed class MontageSectionException : InvalidOperationException
{
    /// <summary>Why the call was refused.</summary>
    public MontageSectionError Error { get; }

    internal MontageSectionException(MontageSectionError error, string message)
        : base(message) => Error = error;

    /// <summary>
    /// Throw what a native call failed with. A dead entity, and one without the component, is
    /// <see cref="MontageSectionError.NotActive"/>.
    /// </summary>
    internal static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status == StatusCode.Ok)
            return;
        InvalidOperationException failure = AnimationRefusals.Failure(status, message);
        throw failure.GetType() == typeof(InvalidOperationException)
        && status is StatusCode.EntityDead or StatusCode.ComponentNotFound
            ? new MontageSectionException(MontageSectionError.NotActive, failure.Message)
            : failure;
    }
}
