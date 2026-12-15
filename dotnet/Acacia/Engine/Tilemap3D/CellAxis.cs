namespace Acacia.Engine.Tilemap3D;

/// <summary>A signed cell axis, in the order <see cref="CellOrientation"/> indices use.</summary>
public enum CellAxis : byte
{
    /// <summary>+Y, the untilted up axis.</summary>
    PositiveY = 0,

    /// <summary>-Y.</summary>
    NegativeY = 1,

    /// <summary>+X.</summary>
    PositiveX = 2,

    /// <summary>-X.</summary>
    NegativeX = 3,

    /// <summary>+Z.</summary>
    PositiveZ = 4,

    /// <summary>-Z.</summary>
    NegativeZ = 5,
}
