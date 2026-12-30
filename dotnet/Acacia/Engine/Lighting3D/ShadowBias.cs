#nullable enable

namespace Acacia.Engine.Lighting3D;

/// <summary>Per-light shadow bias overrides replacing the renderer's shadow bias settings.</summary>
public readonly record struct ShadowBias(float Depth, float Slope, float Normal)
{
    public ShadowBias()
        : this(0.005f, 1.5f, 0.02f) { }
}
