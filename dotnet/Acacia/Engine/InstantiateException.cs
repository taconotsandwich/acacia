namespace Acacia.Engine;

/// <summary>A node was not copied, and the world is unchanged.</summary>
public sealed class InstantiateException : InvalidOperationException
{
    /// <summary>Why the call was refused.</summary>
    public InstantiateError Error { get; }

    internal InstantiateException(InstantiateError error, string message)
        : base(message) => Error = error;

    /// <summary>
    /// Throw what a native clone failed with: an <see cref="InstantiateException"/> for a reason
    /// <see cref="InstantiateError"/> lists, else an <see cref="InvalidOperationException"/>.
    /// </summary>
    internal static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status == StatusCode.Ok)
            return;
        string described = NativeErrors.Describe(message, status);
        throw status switch
        {
            StatusCode.EntityDead => new InstantiateException(InstantiateError.PrototypeDead, described),
            StatusCode.InvalidArgument => new InstantiateException(InstantiateError.PrototypeNotCloneable, described),
            _ => new InvalidOperationException(described),
        };
    }
}
