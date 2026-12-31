#nullable enable

namespace Acacia.Engine.Rendering;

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
                $"TextureFormat.{format} is not supported for RuntimeRenderTexture."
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
