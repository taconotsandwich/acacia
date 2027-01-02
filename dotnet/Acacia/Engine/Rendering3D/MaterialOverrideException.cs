#nullable enable

namespace Acacia.Engine.Rendering3D;

/// <summary>The engine refused a <see cref="MaterialOverrides"/> call and changed nothing.</summary>
public sealed class MaterialOverrideException : InvalidOperationException
{
    private const byte NoError = byte.MaxValue;

    /// <summary>Why the call was refused.</summary>
    public MaterialOverrideError Error { get; }

    internal MaterialOverrideException(MaterialOverrideError error, string message)
        : base(message) => Error = error;

    /// <summary>
    /// Throw what a native call failed with: a <see cref="MaterialOverrideException"/> for a reason
    /// <see cref="MaterialOverrideError"/> lists, else an <see cref="InvalidOperationException"/>.
    /// </summary>
    internal static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status == StatusCode.Ok)
            return;
        byte error = NativeMethods.acacia_rendering_last_error();
        message = NativeErrors.Describe(message, status);
        if (error == NoError)
            throw new InvalidOperationException(message);
        throw new MaterialOverrideException((MaterialOverrideError)error, message);
    }
}
