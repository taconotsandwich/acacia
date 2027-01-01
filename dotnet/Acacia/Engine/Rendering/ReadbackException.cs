#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>A GPU readback or a screen capture failed, or was read before it was done.</summary>
public sealed class ReadbackException : InvalidOperationException
{
    private const byte NoError = byte.MaxValue;

    /// <summary>Why the call failed.</summary>
    public ReadbackError Error { get; }

    internal ReadbackException(ReadbackError error, string message, Exception? innerException = null)
        : base(message, innerException) => Error = error;

    /// <summary>
    /// Throw what a native readback call failed with: a <see cref="ReadbackException"/> for a reason
    /// <see cref="ReadbackError"/> lists, else an <see cref="InvalidOperationException"/>.
    /// </summary>
    internal static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status == StatusCode.Ok)
            return;
        byte error = NativeMethods.acacia_readback_last_error();
        message = NativeErrors.Describe(message, status);
        if (error == NoError)
            throw new InvalidOperationException(message);
        throw new ReadbackException((ReadbackError)error, message);
    }
}
