#nullable enable

namespace Acacia.Engine.Rendering3D;

/// <summary>The engine refused a value of a <see cref="BillboardRenderer"/>.</summary>
public sealed class BillboardRendererException : InvalidOperationException
{
    private const byte NoError = byte.MaxValue;

    /// <summary>Why the call was refused.</summary>
    public BillboardRendererError Error { get; }

    internal BillboardRendererException(BillboardRendererError error, string message)
        : base(message) => Error = error;

    /// <summary>
    /// Throw what a native call failed with: a <see cref="BillboardRendererException"/> for a reason
    /// <see cref="BillboardRendererError"/> lists, else an <see cref="InvalidOperationException"/>.
    /// </summary>
    internal static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status == StatusCode.Ok)
            return;
        byte error = NativeMethods.acacia_rendering_last_error();
        message = NativeErrors.Describe(message, status);
        if (error == NoError)
            throw new InvalidOperationException(message);
        throw new BillboardRendererException((BillboardRendererError)error, message);
    }
}
