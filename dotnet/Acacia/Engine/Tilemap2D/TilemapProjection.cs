namespace Acacia.Engine.Tilemap2D;

/// <summary>World-space projection mode of a <see cref="Tilemap2D"/> grid.</summary>
public enum TilemapProjection : byte
{
    /// <summary>Axis-aligned square grid.</summary>
    Orthogonal = 0,

    /// <summary>Isometric diamond grid.</summary>
    Isometric = 1,

    /// <summary>Diamonds in offset rows or columns, every other line shifted
    /// half a cell.</summary>
    Staggered = 2,

    /// <summary>Hexagons in offset rows or columns, every other line shifted
    /// half a cell.</summary>
    Hexagonal = 3,
}
