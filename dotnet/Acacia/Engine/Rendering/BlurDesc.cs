#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>
/// Descriptor for a separable Gaussian blur from <see cref="Source"/> into <see cref="Destination"/>.
/// </summary>
public readonly struct BlurDesc
{
    public BlurDesc(RenderTextureHandle source, RenderTextureHandle destination, float sigma)
    {
        Source = source;
        Destination = destination;
        Sigma = sigma;
    }

    public RenderTextureHandle Source { get; }

    public RenderTextureHandle Destination { get; }

    public float Sigma { get; init; }
}
