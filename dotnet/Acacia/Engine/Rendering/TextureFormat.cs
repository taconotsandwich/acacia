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
}

internal static class TextureFormatGuards
{
    internal static void ThrowIfUnsupportedRenderTextureFormat(TextureFormat format, string paramName)
    {
        EnumGuards.ThrowIfUndefined(format, paramName);
        if (
            format
            is not (
                TextureFormat.Rgba8UnormSrgb
                or TextureFormat.Rgba16Float
                or TextureFormat.R32Float
                or TextureFormat.Rgba32Float
                or TextureFormat.Rg11B10Ufloat
            )
        )
        {
            throw new ArgumentOutOfRangeException(
                paramName,
                format,
                $"TextureFormat.{format} is not supported for RenderTexture."
            );
        }
    }

    internal static void ThrowIfUnsupportedRuntimeTextureFormat(TextureFormat format, string paramName)
    {
        EnumGuards.ThrowIfUndefined(format, paramName);
        if (
            format
            is not (
                TextureFormat.Rgba8UnormSrgb
                or TextureFormat.Rgba16Float
                or TextureFormat.R32Float
                or TextureFormat.Rgba8Unorm
                or TextureFormat.Rg8Unorm
                or TextureFormat.R8Unorm
                or TextureFormat.Rg16Float
            )
        )
        {
            throw new ArgumentOutOfRangeException(
                paramName,
                format,
                $"TextureFormat.{format} is not supported for RuntimeTexture."
            );
        }
    }
}
