namespace Acacia.Engine.Animation;

/// <summary>Turns a failed native animation call into the exception that names its reason.</summary>
internal static class AnimationRefusals
{
    /// <summary>The failure of a native call that answered <paramref name="status"/>.</summary>
    internal static InvalidOperationException Failure(StatusCode status, string message) =>
        Failure(status, message, static (_, _, _) => null);

    /// <summary>
    /// <see cref="Failure(StatusCode, string)"/>, asking <paramref name="other"/> for the error types that are not
    /// shared by 2D and 3D.
    /// </summary>
    internal static InvalidOperationException Failure(
        StatusCode status,
        string message,
        Func<RefusalKind, byte, string, InvalidOperationException?> other
    )
    {
        (RefusalKind Kind, byte Error)? refusal = NativeErrors.TakeRefusal();
        string text = NativeErrors.Describe(message, status);
        if (refusal is not { } refused)
            return new InvalidOperationException(text);
        byte error = refused.Error;
        return refused.Kind switch
        {
            RefusalKind.AnimationPlay => new AnimationPlayException((AnimationPlayError)error, text),
            RefusalKind.GraphInstance => new GraphInstanceException((GraphInstanceError)error, text),
            RefusalKind.MontageSection => new MontageSectionException((MontageSectionError)error, text),
            RefusalKind.RagdollTransition => new RagdollTransitionException((RagdollTransitionError)error, text),
            RefusalKind.AnimationCheckpoint => new AnimationCheckpointException((AnimationCheckpointError)error, text),
            _ => other(refused.Kind, error, text) ?? new InvalidOperationException(text),
        };
    }
}
