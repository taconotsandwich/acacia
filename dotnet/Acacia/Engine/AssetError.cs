namespace Acacia.Engine;

/// <summary>Why <see cref="Assets"/> or an <see cref="AssetHandle{T}"/> refused a call.</summary>
public enum AssetError : byte
{
    /// <summary>This build cannot reach any assets.</summary>
    Unavailable = 0,

    /// <summary>The world has no asset server to load assets from.</summary>
    NoAssetServer = 1,

    /// <summary>The handle stands for no asset.</summary>
    InvalidHandle = 2,

    /// <summary>The handle was already released.</summary>
    HandleReleased = 3,

    /// <summary>The catalog has no asset under the id or key.</summary>
    AssetIdNotFound = 4,

    /// <summary>The asset is not loaded, or is not of the type asked for.</summary>
    NotLoaded = 5,

    /// <summary>The asset failed to load.</summary>
    LoadFailed = 6,

    /// <summary>The catalog files the asset under another type than the one asked for.</summary>
    WrongType = 7,

    /// <summary>The catalog data is empty or cannot be read.</summary>
    InvalidCatalog = 8,
}
