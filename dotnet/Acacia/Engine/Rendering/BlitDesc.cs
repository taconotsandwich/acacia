#nullable enable
using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Rendering;

/// <summary>Descriptor for a fullscreen texture blit, optionally shaded with a material.</summary>
public readonly struct BlitDesc
{
    public BlitDesc(RenderTextureHandle source, RenderTextureHandle destination)
    {
        Source = source;
        Destination = destination;
        Tint = Color.White;
    }

    public RenderTextureHandle Source { get; }

    public RenderTextureHandle Destination { get; }

    public Color Tint { get; init; }

    public AssetId? Material { get; init; }

    public uint PassIndex { get; init; }
}
