#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>Optional fixed-function raster state overrides applied to a renderer list.</summary>
public readonly struct RenderStateBlock
{
    public RenderStateBlock() { }

    public bool? DepthTest { get; init; }

    public bool? DepthWrite { get; init; }

    public bool? DoubleSided { get; init; }

    public bool? ColorWrite { get; init; }

    public int? DepthBias { get; init; }

    public float? DepthBiasSlopeScale { get; init; }

    public uint? StencilReference { get; init; }
}
