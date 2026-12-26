namespace Acacia.Engine.Rendering2D;

/// <summary>
/// How a <see cref="Camera2D"/> filters its intermediate render target when upscaling into the
/// output viewport.
/// </summary>
public enum PixelUpscaleFilter : byte
{
    /// <summary>Exact integer texel sampling, keeping pixel art crisp.</summary>
    Nearest = 0,

    /// <summary>
    /// Analytical box-overlap anti-shimmer filter: exact nearest at integer scales and inside
    /// texel interiors, 1-screen-pixel linear transitions across texel boundaries at fractional
    /// scales, and smooth bilinear below 1x.
    /// </summary>
    SharpBilinear = 1,

    /// <summary>Smooth hardware bilinear interpolation across texels.</summary>
    Linear = 2,
}
