#nullable enable

namespace Acacia.Engine.Terrain2D;

/// <summary>A <see cref="Terrain2D"/> call failed and changed nothing.</summary>
public sealed class Terrain2DException : InvalidOperationException
{
    private const byte NoError = byte.MaxValue;

    /// <summary>Why the call failed.</summary>
    public Terrain2DError Error { get; }

    private Terrain2DException(Terrain2DError error, string message)
        : base(message) => Error = error;

    /// <summary>
    /// Throw what a native call failed with: a <see cref="Terrain2DException"/> for a reason
    /// <see cref="Terrain2DError"/> lists, else an <see cref="InvalidOperationException"/>.
    /// </summary>
    internal static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status == StatusCode.Ok)
            return;
        byte error = NativeMethods.acacia_terrain2d_last_error();
        message = NativeErrors.Describe(message, status);
        if (error == NoError)
            throw new InvalidOperationException(message);
        throw new Terrain2DException((Terrain2DError)error, message);
    }
}
