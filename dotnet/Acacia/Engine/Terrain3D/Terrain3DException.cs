#nullable enable

namespace Acacia.Engine.Terrain3D;

/// <summary>A setting of a <see cref="Terrain3D"/> was refused; the terrain keeps the value it had.</summary>
public sealed class Terrain3DException : InvalidOperationException
{
    private const byte NoError = byte.MaxValue;

    /// <summary>Why the call failed.</summary>
    public Terrain3DError Error { get; }

    private Terrain3DException(Terrain3DError error, string message)
        : base(message) => Error = error;

    /// <summary>
    /// Throw what a native call failed with: a <see cref="Terrain3DException"/> for a reason
    /// <see cref="Terrain3DError"/> lists, else an <see cref="InvalidOperationException"/>.
    /// </summary>
    internal static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status == StatusCode.Ok)
            return;
        byte error = NativeMethods.acacia_terrain3d_last_error();
        message = NativeErrors.Describe(message, status);
        if (error == NoError)
            throw new InvalidOperationException(message);
        throw new Terrain3DException((Terrain3DError)error, message);
    }
}
