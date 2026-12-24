namespace Acacia.Engine.Tilemap;

/// <summary>The axis along which a staggered or hexagonal tilemap shifts
/// every other line by half a cell.</summary>
/// <remarks>A <c>Tilemap3D</c> lays its cells out in the X-Z plane, so
/// <see cref="Y"/> names its Z axis there.</remarks>
public enum TilemapStaggerAxis : byte
{
    /// <summary>Every other column shifts.</summary>
    X = 0,

    /// <summary>Every other row shifts.</summary>
    Y = 1,
}
