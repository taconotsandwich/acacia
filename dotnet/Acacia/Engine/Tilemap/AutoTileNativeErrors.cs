namespace Acacia.Engine.Tilemap;

/// <summary>
/// Shared argument checks and native error-code mapping for 2D and 3D
/// auto-tile calls.
/// </summary>
internal static class AutoTileNativeErrors
{
    internal static uint RequireSetIndex(int set)
    {
        if (set < 0)
            throw new ArgumentOutOfRangeException(nameof(set), set, "Auto-tile set index must be non-negative.");
        return checked((uint)set);
    }

    internal static uint RequireTerrainIndex(int terrain)
    {
        if (terrain < 0)
            throw new ArgumentOutOfRangeException(
                nameof(terrain),
                terrain,
                "Auto-tile terrain index must be non-negative."
            );
        return checked((uint)terrain);
    }

    internal static void ThrowIfFailed(StatusCode status, byte errorCode, int set, int? terrain, string operation)
    {
        if (status == StatusCode.Ok)
        {
            if (errorCode != (byte)AutoTileFfiError.None)
                throw new InvalidOperationException(
                    $"{operation}: native call returned Ok with auto-tile error code {errorCode}."
                );
            return;
        }
        if (errorCode == (byte)AutoTileFfiError.None)
        {
            NativeErrors.ThrowIfFailed(status, operation);
            return;
        }
        string detail = NativeErrors.Describe(operation, status);
        switch ((AutoTileFfiError)errorCode)
        {
            case AutoTileFfiError.SetOutOfRange:
                throw new ArgumentOutOfRangeException(nameof(set), set, detail);
            case AutoTileFfiError.TerrainOutOfRange when terrain is { } terrainValue:
                throw new ArgumentOutOfRangeException(nameof(terrain), terrainValue, detail);
            case AutoTileFfiError.NoTile:
                throw new AutoTileException(AutoTileError.NoTile, detail);
            case AutoTileFfiError.BoundsOverflow:
                throw new AutoTileException(AutoTileError.BoundsOverflow, detail);
            case AutoTileFfiError.BoundsAllocation:
                throw new AutoTileException(AutoTileError.BoundsAllocation, detail);
            case AutoTileFfiError.TilesetNotLoaded:
                throw new AutoTileException(AutoTileError.TilesetNotLoaded, detail);
            default:
                throw new InvalidOperationException($"{detail} (unknown auto-tile error code {errorCode})");
        }
    }
}
