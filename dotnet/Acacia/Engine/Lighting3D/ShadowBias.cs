#nullable enable

namespace Acacia.Engine.Lighting3D;

/// <summary>
/// Per-light shadow bias overrides. Leaving <c>ShadowBias</c> as <c>null</c> on a light uses the
/// renderer's shadow bias settings, including any active camera override.
/// </summary>
/// <param name="Depth">
/// Constant depth bias. For spot and point lights, a distance in world metres along the map's
/// forward axis, subtracted from the receiver's distance before projection. For directional
/// cascades and area lights, a fraction of the shadow map's [0, 1] depth range subtracted after
/// projection.
/// </param>
/// <param name="Slope">Hardware slope-scaled depth bias multiplier applied in the shadow depth pass.</param>
/// <param name="Normal">Receiver surface-normal offset in world metres applied when sampling shadows.</param>
public readonly record struct ShadowBias(float Depth, float Slope, float Normal)
{
    public ShadowBias()
        : this(0.005f, 1.5f, 0.02f) { }
}
