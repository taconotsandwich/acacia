#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>Why a <see cref="RuntimeRenderTexture"/> call was refused.</summary>
public enum RuntimeRenderTextureError : byte
{
    /// <summary>The width or the height is zero.</summary>
    ZeroSize = 0,

    /// <summary>A render texture cannot have the format.</summary>
    UnsupportedFormat = 1,

    /// <summary>A side is longer than this device's textures can be.</summary>
    SideOverLimit = 2,

    /// <summary>The sample count is not 1, 2, 4 or 8.</summary>
    InvalidSampleCount = 3,

    /// <summary>The engine no longer has the texture, as after the world it was made in ended.</summary>
    InvalidHandle = 4,

    /// <summary>The world has no render textures.</summary>
    MissingResource = 5,
}
