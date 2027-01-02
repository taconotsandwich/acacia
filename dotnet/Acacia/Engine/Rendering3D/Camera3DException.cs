#nullable enable

namespace Acacia.Engine.Rendering3D;

/// <summary>A <see cref="Camera3D"/> refused a value or a call.</summary>
public sealed class Camera3DException : InvalidOperationException
{
    private const byte NoError = byte.MaxValue;

    /// <summary>Why the call was refused.</summary>
    public Camera3DError Error { get; }

    internal Camera3DException(Camera3DError error, string message)
        : base(message) => Error = error;

    /// <summary>
    /// Throw what a native call failed with: a <see cref="Camera3DException"/> for a reason
    /// <see cref="Camera3DError"/> lists, else an <see cref="InvalidOperationException"/>.
    /// </summary>
    internal static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status == StatusCode.Ok)
            return;
        byte error = NativeMethods.acacia_rendering_last_error();
        message = NativeErrors.Describe(message, status);
        if (error == NoError)
            throw new InvalidOperationException(message);
        throw new Camera3DException((Camera3DError)error, message);
    }
}
