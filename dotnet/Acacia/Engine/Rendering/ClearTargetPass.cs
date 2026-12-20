#nullable enable
using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Rendering;

/// <summary>Descriptor for a declared pass that clears a render target.</summary>
public sealed class ClearTargetPass
{
    public ClearTargetPass(AcaciaRenderTarget target)
    {
        Target = target;
    }

    public string Name { get; init; } = string.Empty;
    public AcaciaRenderTarget Target { get; }
    public Color Color { get; init; } = Color.Black;
    public bool ClearDepth { get; init; }
}
