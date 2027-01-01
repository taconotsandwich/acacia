#nullable enable

namespace Acacia.Engine.Rendering3D;

/// <summary>
/// How closely <see cref="acacia.render3d.temporalantialiasingfeature"/> reads and holds a view's history.
/// </summary>
public enum TemporalAntiAliasingQuality
{
    /// <summary>One bilinear history tap, clamped to the colours around the pixel.</summary>
    Low,

    /// <summary>A bicubic history, clamped to the colours around the pixel.</summary>
    Medium,

    /// <summary>A bicubic history, clipped to the spread of the colours around the pixel.</summary>
    High,
}
