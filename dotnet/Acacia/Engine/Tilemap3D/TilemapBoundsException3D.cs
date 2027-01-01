#nullable enable

namespace Acacia.Engine.Tilemap3D;

/// <summary>
/// The bounds of a <see cref="Tilemap3D"/> or a <see cref="TileData3D"/> cannot hold the cells a
/// call asked for; it changed nothing.
/// </summary>
public sealed class TilemapBoundsException3D : InvalidOperationException
{
    private const byte NoError = byte.MaxValue;

    /// <summary>Why the call failed.</summary>
    public TilemapBoundsError3D Error { get; }

    private TilemapBoundsException3D(TilemapBoundsError3D error, string message)
        : base(message) => Error = error;

    /// <summary>
    /// Throw what a native call failed with: a <see cref="TilemapBoundsException3D"/> for a reason
    /// <see cref="TilemapBoundsError3D"/> lists, else an <see cref="InvalidOperationException"/>.
    /// </summary>
    internal static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status == StatusCode.Ok)
            return;
        byte error = NativeMethods.acacia_tilemap3d_last_error();
        message = NativeErrors.Describe(message, status);
        if (error == NoError)
            throw new InvalidOperationException(message);
        throw new TilemapBoundsException3D((TilemapBoundsError3D)error, message);
    }
}
