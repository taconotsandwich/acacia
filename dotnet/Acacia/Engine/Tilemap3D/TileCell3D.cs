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
