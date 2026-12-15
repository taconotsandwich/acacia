namespace Acacia.Engine;

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING
/// <summary>Pixel format for loaded texture assets.</summary>
public enum TextureFormat
{
    /// <summary>Four 8-bit channels in red, green, blue, alpha order.</summary>
    Rgba8 = 0,

    /// <summary>BC7 block-compressed RGBA texture data.</summary>
    Bc7 = 1,

    /// <summary>ASTC 4x4 block-compressed RGBA texture data.</summary>
    Astc4x4 = 2,

    /// <summary>ETC2 block-compressed RGBA texture data.</summary>
    Etc2 = 3,
}
#endif
