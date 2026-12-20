#nullable enable
using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Rendering;

/// <summary>Descriptor for a declared fullscreen blit pass between two color targets.</summary>
public sealed class BlitPass
{
    public BlitPass(AcaciaRenderTarget source, AcaciaRenderTarget destination)
    {
        Source = source;
        Destination = destination;
    }

    public string Name { get; init; } = string.Empty;
    public AcaciaRenderTarget Source { get; }
    public AcaciaRenderTarget Destination { get; }
    public Color Tint { get; init; } = Color.White;
    public bool PublishSceneColor { get; init; }
}
