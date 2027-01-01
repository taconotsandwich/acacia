#nullable enable

namespace Acacia.Engine.Terrain3D;

/// <summary>A tile call of a <see cref="Terrain3D"/> was refused and changed nothing.</summary>
public sealed class TerrainTileException : InvalidOperationException
{
    private const byte NoError = byte.MaxValue;

    /// <summary>Why the call failed.</summary>
    public TerrainTileError Error { get; }

    private TerrainTileException(TerrainTileError error, string message)
        : base(message) => Error = error;

    /// <summary>
    /// Throw what a native call failed with: a <see cref="TerrainTileException"/> for a reason
    /// <see cref="TerrainTileError"/> lists, else an <see cref="InvalidOperationException"/>.
    /// </summary>
    internal static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status == StatusCode.Ok)
            return;
        byte error = NativeMethods.acacia_terrain3d_tile_last_error();
        message = NativeErrors.Describe(message, status);
        if (error == NoError)
            throw new InvalidOperationException(message);
        throw new TerrainTileException((TerrainTileError)error, message);
    }
}
