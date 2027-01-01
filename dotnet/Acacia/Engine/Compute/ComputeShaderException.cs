#nullable enable

namespace Acacia.Engine.Compute;

/// <summary>A <see cref="ComputeShader"/> call failed and changed nothing.</summary>
public sealed class ComputeShaderException : InvalidOperationException
{
    private const byte NoError = byte.MaxValue;

    /// <summary>Why the call failed.</summary>
    public ComputeShaderError Error { get; }

    private ComputeShaderException(ComputeShaderError error, string message)
        : base(message) => Error = error;

    /// <summary>
    /// Throw what a native compute shader call failed with: a <see cref="ComputeShaderException"/> for a reason
    /// <see cref="ComputeShaderError"/> lists, else an <see cref="InvalidOperationException"/>.
    /// </summary>
    internal static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status == StatusCode.Ok)
            return;
        byte error = NativeMethods.acacia_compute_shader_last_error();
        message = NativeErrors.Describe(message, status);
        if (error == NoError)
            throw new InvalidOperationException(message);
        throw new ComputeShaderException((ComputeShaderError)error, message);
    }
}
