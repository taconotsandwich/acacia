#nullable enable

namespace Acacia.Engine.Rendering3D;

/// <summary>
/// How closely <see cref="AcaciaTemporalAntiAliasingFeatureAsset"/> reads and holds a view's history.
/// </summary>
public enum TemporalAntiAliasingQuality : byte
{
    /// <summary>A bicubic history, clamped to the colours around the pixel.</summary>
    Medium = 0,

    /// <summary>One bilinear history tap, clamped to the colours around the pixel.</summary>
    Low = 1,

    /// <summary>A bicubic history, clipped to the spread of the colours around the pixel.</summary>
    High = 2,
}
