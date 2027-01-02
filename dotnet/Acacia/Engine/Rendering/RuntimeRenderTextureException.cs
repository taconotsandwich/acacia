#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>The engine refused a <see cref="RuntimeRenderTexture"/> call.</summary>
public sealed class RuntimeRenderTextureException : InvalidOperationException
{
    private const byte NoError = byte.MaxValue;

    /// <summary>Why the call was refused.</summary>
    public RuntimeRenderTextureError Error { get; }

    internal RuntimeRenderTextureException(RuntimeRenderTextureError error, string message)
        : base(message) => Error = error;

    /// <summary>
    /// Throw what a native call failed with: a <see cref="RuntimeRenderTextureException"/> for a reason
    /// <see cref="RuntimeRenderTextureError"/> lists, else an <see cref="InvalidOperationException"/>.
    /// </summary>
    internal static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status == StatusCode.Ok)
            return;
        byte error = NativeMethods.acacia_rendering_last_error();
        message = NativeErrors.Describe(message, status);
        if (error == NoError)
            throw new InvalidOperationException(message);
        throw new RuntimeRenderTextureException((RuntimeRenderTextureError)error, message);
    }
}
