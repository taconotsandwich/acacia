#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>Texture format codes matching Rust RuntimeTextureFormat.</summary>
public enum RuntimeTextureFormat : byte
{
    RGBA8 = 0,
    RGB8 = 1,
    RG8 = 2,
    R8 = 3,
    RGBA16F = 4,
    RG16F = 5,
    R32F = 6,

    /// <summary>Same bytes as RGBA8 but sampled as sRGB (GPU decodes to linear).</summary>
    RGBA8Srgb = 7,
}
