#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>
/// Descriptor for a separable Gaussian blur from <see cref="Source"/> into <see cref="Destination"/>.
/// </summary>
public readonly struct BlurDesc
{
    public BlurDesc(GraphTextureHandle source, GraphTextureHandle destination, float sigma)
    {
        Source = source;
        Destination = destination;
        Sigma = sigma;
    }

    public GraphTextureHandle Source { get; }

    public GraphTextureHandle Destination { get; }

    public float Sigma { get; init; }
}
