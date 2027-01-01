#nullable enable

namespace Acacia.Engine.Tilemap3D;

/// <summary>Why a tile grid cannot hold the cells a call asked for.</summary>
public enum TilemapBoundsError3D : byte
{
    /// <summary>A cell lies too far out for the bounds to grow to it.</summary>
    Overflow = 0,

    /// <summary>The cells cannot be allocated.</summary>
    Allocation = 1,
}
