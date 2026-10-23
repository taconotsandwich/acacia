using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Tilemap3D;

/// <summary>The value of one <see cref="Tilemap3D"/> cell: a tileset tile id
/// turned to an orientation, or empty.</summary>
/// <param name="TileId">The tileset tile id, or <c>-1</c> for an empty cell.</param>
/// <param name="Orientation">The rotation the tile is drawn and collides with.</param>
public readonly record struct TileCell3D(int TileId, CellOrientation Orientation)
{
    /// <summary>The empty cell: tile id <c>-1</c>, no rotation.</summary>
    public static TileCell3D Empty => new(-1, CellOrientation.Identity);

    /// <summary>Whether the cell holds no tile.</summary>
    public bool IsEmpty => TileId < 0;
}

/// <summary>The first occupied cell a <see cref="Tilemap3D"/> or
/// <see cref="TileData3D"/> raycast meets.</summary>
/// <param name="Cell">The cell hit.</param>
/// <param name="Normal">The outward normal, in cell coordinates, of the face
/// the ray entered through: one axis at -1 or 1. Zero when the ray starts
/// inside the cell.</param>
/// <param name="Distance">How far along the ray the cell starts, in the units
/// the ray was cast in.</param>
/// <param name="Value">The tile in the cell.</param>
public readonly record struct CellHit(Vector3Int Cell, Vector3Int Normal, float Distance, TileCell3D Value);
