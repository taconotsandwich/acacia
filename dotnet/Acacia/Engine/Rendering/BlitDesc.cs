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

    /// <summary>
    /// The factor sampled pixels are multiplied by, linear and not sRGB. A material with a <c>tint</c>,
    /// <c>color</c> or <c>base_color</c> property reads the same numbers there.
    /// </summary>
    public Color Tint { get; init; }

    public AssetId? Material { get; init; }

    public uint PassIndex { get; init; }
}
