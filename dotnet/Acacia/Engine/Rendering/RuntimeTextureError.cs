#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>Why a <see cref="RuntimeTexture"/> call was refused.</summary>
public enum RuntimeTextureError : byte
{
    /// <summary>The width or the height is zero.</summary>
    ZeroSize = 0,

    /// <summary>A runtime texture cannot have the format.</summary>
    UnsupportedFormat = 1,

    /// <summary>The pixels take more bytes than memory can address.</summary>
    SizeOverflow = 2,

    /// <summary>A side is longer than this device's textures can be.</summary>
    SideOverLimit = 3,

    /// <summary>There is no memory for the pixels.</summary>
    Allocation = 4,

    /// <summary>The engine no longer has the texture, as after the world it was made in ended.</summary>
    InvalidHandle = 5,

    /// <summary>The pixel lies outside the texture.</summary>
    PixelOutOfBounds = 6,

    /// <summary>The data is not as long as the texture's pixels.</summary>
    DataLengthMismatch = 7,

    /// <summary>The world has no runtime textures.</summary>
    MissingResource = 8,
}
