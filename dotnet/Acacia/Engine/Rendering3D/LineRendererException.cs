#nullable enable

namespace Acacia.Engine.Rendering3D;

/// <summary>The engine refused a value of a <see cref="LineRenderer"/> or a <see cref="TrailRenderer"/>.</summary>
public sealed class LineRendererException : InvalidOperationException
{
    private const byte NoError = byte.MaxValue;

    /// <summary>Why the call was refused.</summary>
    public LineRendererError Error { get; }

    internal LineRendererException(LineRendererError error, string message)
        : base(message) => Error = error;

    /// <summary>
    /// Throw what a native call failed with: a <see cref="LineRendererException"/> for a reason
    /// <see cref="LineRendererError"/> lists, else an <see cref="InvalidOperationException"/>.
    /// </summary>
    internal static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status == StatusCode.Ok)
            return;
        byte error = NativeMethods.acacia_rendering_last_error();
        message = NativeErrors.Describe(message, status);
        if (error == NoError)
            throw new InvalidOperationException(message);
        throw new LineRendererException((LineRendererError)error, message);
    }
}
