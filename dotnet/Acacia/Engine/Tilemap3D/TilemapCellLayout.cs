namespace Acacia.Engine.Tilemap3D;

/// <summary>How a <see cref="Tilemap3D"/> lays its cells out in the
/// horizontal X-Z plane. Layers stack along Y in every layout.</summary>
public enum TilemapCellLayout : byte
{
    /// <summary>Boxes: a cell covers <c>[cell, cell + 1) * CellSize</c>.</summary>
    Square = 0,

    /// <summary>Hexagonal prisms in offset coordinates: the cell's X and Z
    /// pick its column and row, rows run along +Z, and every other line along
    /// the <see cref="Tilemap3D.StaggerAxis"/> sits half a cell over.</summary>
    Hexagonal = 1,
}
