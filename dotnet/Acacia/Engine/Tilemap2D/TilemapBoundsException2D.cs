#nullable enable

namespace Acacia.Engine.Tilemap2D;

/// <summary>
/// The bounds of a <see cref="Tilemap2D"/> or a <see cref="TileData2D"/> cannot hold the cells a
/// call asked for; it changed nothing.
/// </summary>
public sealed class TilemapBoundsException2D : InvalidOperationException
{
    private const byte NoError = byte.MaxValue;

    /// <summary>Why the call failed.</summary>
    public TilemapBoundsError2D Error { get; }

    private TilemapBoundsException2D(TilemapBoundsError2D error, string message)
        : base(message) => Error = error;

    /// <summary>
    /// Throw what a native call failed with: a <see cref="TilemapBoundsException2D"/> for a reason
    /// <see cref="TilemapBoundsError2D"/> lists, else an <see cref="InvalidOperationException"/>.
    /// </summary>
    internal static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status == StatusCode.Ok)
            return;
        byte error = NativeMethods.acacia_tilemap2d_last_error();
        message = NativeErrors.Describe(message, status);
        if (error == NoError)
            throw new InvalidOperationException(message);
        throw new TilemapBoundsException2D((TilemapBoundsError2D)error, message);
    }
}
