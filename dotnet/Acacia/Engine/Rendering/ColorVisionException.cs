#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>The engine refused a <see cref="ColorVision"/> option.</summary>
public sealed class ColorVisionException : InvalidOperationException
{
    private const byte NoError = byte.MaxValue;

    /// <summary>Why the call was refused.</summary>
    public ColorVisionError Error { get; }

    internal ColorVisionException(ColorVisionError error, string message)
        : base(message) => Error = error;

    /// <summary>
    /// Throw what a native call failed with: a <see cref="ColorVisionException"/> for a reason
    /// <see cref="ColorVisionError"/> lists, else an <see cref="InvalidOperationException"/>.
    /// </summary>
    internal static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status == StatusCode.Ok)
            return;
        byte error = NativeMethods.acacia_rendering_last_error();
        message = NativeErrors.Describe(message, status);
        if (error == NoError)
            throw new InvalidOperationException(message);
        throw new ColorVisionException((ColorVisionError)error, message);
    }
}
