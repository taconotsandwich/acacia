namespace Acacia.Engine;

/// <summary>Why a node was not spawned or created.</summary>
public enum SpawnError : byte
{
    /// <summary>The host cannot spawn nodes.</summary>
    Unavailable = 0,

    /// <summary>The node asset has not finished loading.</summary>
    NotLoaded = 1,

    /// <summary>The node asset failed to load, or the handle names no node asset.</summary>
    InvalidAsset = 2,

    /// <summary>The asset, the placement or the parent cannot be used for a node.</summary>
    InvalidPlacement = 3,

    /// <summary>The parent is not alive.</summary>
    ParentDead = 4,

    /// <summary>The placement or the parent is of another dimension than the node.</summary>
    DimensionMismatch = 5,

    /// <summary>The node name is empty or blank.</summary>
    InvalidName = 6,

    /// <summary>The call was made outside a script callback.</summary>
    OutsideCallback = 7,
}
