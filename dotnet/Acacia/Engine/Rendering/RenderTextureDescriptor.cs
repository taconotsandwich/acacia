#nullable enable

namespace Acacia.Engine.Rendering;

public readonly record struct RenderTextureDescriptor
{
    public RenderTextureDescriptor(int width, int height, RenderTextureFormat format = RenderTextureFormat.Default)
    {
        if (width <= 0 || height <= 0)
            throw new ArgumentException("RenderTexture dimensions must be positive.");
        EnumGuards.ThrowIfUndefined(format, nameof(format));

        Width = width;
        Height = height;
        Format = format;
    }

    public int Width { get; }
    public int Height { get; }
    public RenderTextureFormat Format { get; }
    public bool IsHdr =>
        Format
            is RenderTextureFormat.Rgba16Float
                or RenderTextureFormat.Rgba32Float
                or RenderTextureFormat.Rg11B10Ufloat;

    public static RenderTextureDescriptor Hdr(int width, int height)
    {
        return new RenderTextureDescriptor(width, height, RenderTextureFormat.Rgba16Float);
    }

    public static RenderTextureDescriptor Ldr(int width, int height)
    {
        return new RenderTextureDescriptor(width, height, RenderTextureFormat.Default);
    }
}
