namespace Acacia.Engine.Tilemap;

/// <summary>Which lines of a staggered or hexagonal tilemap shift by half a
/// cell along the <see cref="TilemapStaggerAxis"/>.</summary>
public enum TilemapStaggerIndex : byte
{
    /// <summary>The odd lines shift.</summary>
    Odd = 0,

    /// <summary>The even lines shift.</summary>
    Even = 1,
}
