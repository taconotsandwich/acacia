#nullable enable

namespace Acacia.Engine.Lighting3D;

/// <summary>
/// Per-light shadow bias overrides. Leaving <c>ShadowBias</c> as <c>null</c> on a light uses the
/// renderer's shadow bias settings, including any active camera override. An unset value has the defaults of its
/// properties.
/// </summary>
public readonly record struct ShadowBias
{
    private const float DefaultDepth = 0.005f;
    private const float DefaultSlope = 1.5f;
    private const float DefaultNormal = 0.02f;

    private readonly float? _depth;
    private readonly float? _slope;
    private readonly float? _normal;

    /// <summary>
    /// Constant depth bias in world metres along the map's forward axis, subtracted before projection
    /// for local (spot, point, and area) lights or divided by each cascade's depth range for
    /// directional cascades (the sun). 0.005 unless set.
    /// </summary>
    public float Depth
    {
        get => _depth ?? DefaultDepth;
        init => _depth = Unset.Store(value, DefaultDepth);
    }

    /// <summary>
    /// Hardware slope-scaled depth bias multiplier applied in the shadow depth pass. 1.5 unless set.
    /// </summary>
    public float Slope
    {
        get => _slope ?? DefaultSlope;
        init => _slope = Unset.Store(value, DefaultSlope);
    }

    /// <summary>
    /// Receiver surface-normal offset in world metres applied when sampling shadows. 0.02 unless set.
    /// </summary>
    public float Normal
    {
        get => _normal ?? DefaultNormal;
        init => _normal = Unset.Store(value, DefaultNormal);
    }
}
