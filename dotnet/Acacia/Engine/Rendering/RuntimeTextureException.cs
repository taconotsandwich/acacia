#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>The engine refused a <see cref="RuntimeTexture"/> call.</summary>
public sealed class RuntimeTextureException : InvalidOperationException
{
    private const byte NoError = byte.MaxValue;

    /// <summary>Why the call was refused.</summary>
    public RuntimeTextureError Error { get; }

    internal RuntimeTextureException(RuntimeTextureError error, string message)
        : base(message) => Error = error;

    /// <summary>The reason the last texture call on this thread was refused with, if it has one.</summary>
    internal static RuntimeTextureError? LastError =>
        NativeMethods.acacia_rendering_last_error() is var error and not NoError ? (RuntimeTextureError)error : null;

    /// <summary>
    /// Throw what a native call failed with: a <see cref="RuntimeTextureException"/> for a reason
    /// <see cref="RuntimeTextureError"/> lists, else an <see cref="InvalidOperationException"/>.
    /// </summary>
    internal static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status == StatusCode.Ok)
            return;
        message = NativeErrors.Describe(message, status);
        if (LastError is not { } error)
            throw new InvalidOperationException(message);
        throw new RuntimeTextureException(error, message);
    }
}
