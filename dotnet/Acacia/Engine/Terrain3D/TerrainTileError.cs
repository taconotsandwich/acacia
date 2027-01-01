#nullable enable

namespace Acacia.Engine.Terrain3D;

/// <summary>Why a terrain tile call was refused.</summary>
public enum TerrainTileError : byte
{
    /// <summary>The entity has no terrain.</summary>
    NotTerrain = 0,

    /// <summary>The cell is outside the grid of the terrain.</summary>
    OutsideGrid = 1,

    /// <summary>The terrain data has not loaded.</summary>
    DataNotLoaded = 2,

    /// <summary>The resolution of the terrain data is too large for a tile.</summary>
    ResolutionOverflow = 3,

    /// <summary>The heights do not number the vertices of a tile.</summary>
    HeightsLength = 4,

    /// <summary>A height is not finite.</summary>
    NonFiniteHeight = 5,

    /// <summary>The splat weights are neither empty nor one splatmap.</summary>
    SplatsLength = 6,

    /// <summary>The hole flags are neither empty nor one for each vertex.</summary>
    HolesLength = 7,

    /// <summary>The terrain has not spawned a tile for the cell yet, as it does on its first tick.</summary>
    NotSpawned = 8,

    /// <summary>The cell holds a tile already, or the terrain data lists one for it.</summary>
    Occupied = 9,

    /// <summary>The tile at the cell is not resident.</summary>
    NotResident = 10,

    /// <summary>A loader replaced the tile while the update ran.</summary>
    ReloadRaced = 11,

    /// <summary>No tile is at the cell.</summary>
    NoTile = 12,

    /// <summary>The tile at the cell streams in and out and no script made it.</summary>
    NotScripted = 13,
}
