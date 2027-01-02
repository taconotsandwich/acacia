namespace Acacia.Engine;

/// <summary>A teleport was refused, and the node has not moved.</summary>
public sealed class TeleportException : InvalidOperationException
{
    /// <summary>Why the call was refused.</summary>
    public TeleportError Error { get; }

    internal TeleportException(TeleportError error, string message)
        : base(message) => Error = error;

    /// <summary>
    /// Throw a <see cref="TeleportException"/> when the host has no package for the pose's dimension.
    /// </summary>
    internal static void ThrowIfRefused(StatusCode status, string message)
    {
        if (status == StatusCode.DimensionMismatch)
            throw new TeleportException(TeleportError.DimensionMismatch, NativeErrors.Describe(message, status));
    }
}
