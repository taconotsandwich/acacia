#nullable enable

namespace Acacia.Engine.Compute;

/// <summary>A <see cref="ComputeBuffer"/> call failed and changed nothing.</summary>
public sealed class ComputeBufferException : InvalidOperationException
{
    private const byte NoError = byte.MaxValue;

    /// <summary>Why the call failed.</summary>
    public ComputeBufferError Error { get; }

    private ComputeBufferException(ComputeBufferError error, string message)
        : base(message) => Error = error;

    /// <summary>
    /// Throw what a native compute buffer call failed with: a <see cref="ComputeBufferException"/> for a reason
    /// <see cref="ComputeBufferError"/> lists, else an <see cref="InvalidOperationException"/>.
    /// </summary>
    internal static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status == StatusCode.Ok)
            return;
        byte error = NativeMethods.acacia_compute_buffer_last_error();
        message = NativeErrors.Describe(message, status);
        if (error == NoError)
            throw new InvalidOperationException(message);
        throw new ComputeBufferException((ComputeBufferError)error, message);
    }
}
