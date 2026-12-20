#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>Descriptor for a declared separable Gaussian blur pass between two color targets.</summary>
public sealed class BlurPass
{
    public BlurPass(AcaciaRenderTarget source, AcaciaRenderTarget destination)
    {
        Source = source;
        Destination = destination;
    }

    public string Name { get; init; } = string.Empty;
    public AcaciaRenderTarget Source { get; }
    public AcaciaRenderTarget Destination { get; }
    public float Sigma { get; init; } = 2.0f;
    public bool PublishSceneColor { get; init; }
}
