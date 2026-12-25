namespace Acacia.Engine.Rendering;

/// <summary>How a text renderer rasterizes and samples glyph masks in the shared glyph atlas.</summary>
public enum GlyphRasterMode : byte
{
    /// <summary>Antialiased alpha coverage bitmap rasterized at the view's pixel scale.</summary>
    Smooth = 0,

    /// <summary>Resolution-independent signed distance field (the default for world-space text).</summary>
    Sdf = 1,

    /// <summary>
    /// Unhinted 1-bit binary pixel-art mask sampled with nearest-neighbour filtering and snapped to whole pixels.
    /// </summary>
    Pixel = 2,
}
