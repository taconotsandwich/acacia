namespace Acacia.Engine.Animation2D;

/// <summary>Why a <see cref="RuntimeSkin2D"/> could not be made or changed.</summary>
public enum RuntimeSkin2DError : byte
{
    /// <summary>The world keeps no runtime skins.</summary>
    NoSkinStore = 0,

    /// <summary>The skeleton or skin reference is empty.</summary>
    EmptyAsset = 1,

    /// <summary>The asset is not in the asset catalog, or has not loaded.</summary>
    UnresolvedAsset = 2,

    /// <summary>The source skin is made for another skeleton.</summary>
    SkeletonMismatch = 3,

    /// <summary>The runtime skin was disposed.</summary>
    SkinNotFound = 4,

    /// <summary>The source skin has no such entry in the slot.</summary>
    SlotEntryNotFound = 5,

    /// <summary>The world holds as many runtime skins or entries as it can.</summary>
    CapacityExceeded = 6,

    /// <summary>The world that held the runtime skin is gone.</summary>
    WorldDropped = 7,
}
