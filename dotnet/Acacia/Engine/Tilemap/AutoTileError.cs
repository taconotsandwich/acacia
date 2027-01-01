#nullable enable

namespace Acacia.Engine.Tilemap;

/// <summary>Why an auto-tile call of a tilemap failed.</summary>
public enum AutoTileError : byte
{
    /// <summary>The set has no tile for the terrain.</summary>
    NoTile = 0,

    /// <summary>The cells lie too far out for the bounds to grow to them.</summary>
    BoundsOverflow = 1,

    /// <summary>The cells the bounds grow by cannot be allocated.</summary>
    BoundsAllocation = 2,

    /// <summary>The tileset has not loaded.</summary>
    TilesetNotLoaded = 3,
}
