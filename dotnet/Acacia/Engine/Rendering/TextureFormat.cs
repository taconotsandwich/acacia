#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>Pixel format for render textures and runtime textures.</summary>
public enum TextureFormat : byte
{
    /// <summary>8-bit sRGB RGBA.</summary>
    Rgba8UnormSrgb = 0,

    /// <summary>16-bit float RGBA.</summary>
    Rgba16Float = 1,

    /// <summary>32-bit float single channel.</summary>
    R32Float = 2,

    /// <summary>32-bit float RGBA.</summary>
    Rgba32Float = 3,

    /// <summary>Packed 11/11/10-bit unsigned float RGB.</summary>
    Rg11B10Ufloat = 4,

    /// <summary>8-bit linear RGBA.</summary>
    Rgba8Unorm = 5,

    /// <summary>8-bit linear RG.</summary>
    Rg8Unorm = 6,

    /// <summary>8-bit linear R.</summary>
    R8Unorm = 7,

    /// <summary>16-bit float RG.</summary>
    Rg16Float = 8,

    /// <summary>32-bit float depth.</summary>
    Depth32Float = 9,

    /// <summary>24-bit or 32-bit depth.</summary>
    Depth24Plus = 10,

    /// <summary>24-bit or 32-bit depth with 8-bit stencil.</summary>
    Depth24PlusStencil8 = 11,
}
