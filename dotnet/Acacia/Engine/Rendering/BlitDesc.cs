#nullable enable
using System.Numerics;

namespace Acacia.Engine.Rendering;

/// <summary>Descriptor for a fullscreen texture blit, optionally shaded with a material.</summary>
public readonly partial struct BlitDesc
{
    private readonly Vector4? _tint;

    public BlitDesc(GraphTextureHandle source, GraphTextureHandle destination)
    {
        Source = source;
        Destination = destination;
    }

    public GraphTextureHandle Source { get; }

    public GraphTextureHandle Destination { get; }

    /// <summary>
    /// The factor sampled pixels are multiplied by, 1 in every channel unless set. Its numbers are linear and
    /// may exceed 1. A material with a <c>tint</c>, <c>color</c> or <c>base_color</c> property reads the same
    /// numbers there.
    /// </summary>
    public Vector4 Tint
    {
        get => _tint ?? Vector4.One;
        init => _tint = value;
    }

    /// <summary>The asset of the material that shades the blit, which 3D rendering gives a type.</summary>
    internal AssetId? MaterialAssetId { get; init; }

    public int PassIndex { get; init; }
}
