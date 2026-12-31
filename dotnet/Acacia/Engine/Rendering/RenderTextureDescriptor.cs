#nullable enable

namespace Acacia.Engine.Rendering;

public readonly record struct RenderTextureDescriptor
{
    public RenderTextureDescriptor(int width, int height, TextureFormat format = TextureFormat.Rgba8UnormSrgb)
    {
        if (width <= 0 || height <= 0)
            throw new ArgumentException("RuntimeRenderTexture dimensions must be positive.");
        TextureFormatGuards.ThrowIfUnsupportedRenderTextureFormat(format, nameof(format));

        Width = width;
        Height = height;
        Format = format;
    }

    public int Width { get; }
    public int Height { get; }
    public TextureFormat Format { get; }
    public bool IsHdr =>
        Format is TextureFormat.Rgba16Float or TextureFormat.Rgba32Float or TextureFormat.Rg11B10Ufloat;

    public static RenderTextureDescriptor Hdr(int width, int height)
    {
        return new RenderTextureDescriptor(width, height, TextureFormat.Rgba16Float);
    }

    public static RenderTextureDescriptor Ldr(int width, int height)
    {
        return new RenderTextureDescriptor(width, height, TextureFormat.Rgba8UnormSrgb);
    }
}
