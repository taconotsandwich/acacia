#nullable enable

namespace Acacia.Engine.Lighting3D;

/// <summary>
/// A 3D light, reflection probe or probe volume refused a value and keeps the one it had.
/// </summary>
public sealed class Light3DException : InvalidOperationException
{
    private const byte NoError = byte.MaxValue;

    /// <summary>The rule the value broke.</summary>
    public Light3DError Error { get; }

    private Light3DException(Light3DError error, string message)
        : base(message) => Error = error;

    /// <summary>
    /// Throw what a native set of a light, reflection probe or probe volume failed with: a
    /// <see cref="Light3DException"/> for a refused value, else an <see cref="InvalidOperationException"/>.
    /// </summary>
    internal static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status == StatusCode.Ok)
            return;
        byte error = NativeMethods.acacia_light3d_last_error();
        message = NativeErrors.Describe(message, status);
        if (error == NoError)
            throw new InvalidOperationException(message);
        throw new Light3DException((Light3DError)error, message);
    }
}
