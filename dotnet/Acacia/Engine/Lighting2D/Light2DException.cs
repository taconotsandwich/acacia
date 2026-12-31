#nullable enable

namespace Acacia.Engine.Lighting2D;

/// <summary>A 2D light refused a value and keeps the one it had.</summary>
public sealed class Light2DException : InvalidOperationException
{
    private const byte NoError = byte.MaxValue;

    /// <summary>The rule the value broke.</summary>
    public Light2DError Error { get; }

    private Light2DException(Light2DError error, string message)
        : base(message) => Error = error;

    /// <summary>
    /// Throw what a native set of a 2D light failed with: a <see cref="Light2DException"/> for a refused
    /// value, else an <see cref="InvalidOperationException"/>.
    /// </summary>
    internal static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status == StatusCode.Ok)
            return;
        byte error = NativeMethods.acacia_light2d_last_error();
        message = NativeErrors.Describe(message, status);
        if (error == NoError)
            throw new InvalidOperationException(message);
        throw new Light2DException((Light2DError)error, message);
    }
}
