namespace Acacia.Engine.Rendering2D;

/// <summary>
/// How a pixel-perfect <see cref="Camera2D"/> fits <see cref="Camera2D.ReferenceResolution"/>
/// into an output viewport.
/// </summary>
public enum PixelFramingMode : byte
{
    /// <summary>
    /// Preserves the exact reference resolution with centered letterbox or pillarbox bars.
    /// </summary>
    Letterbox = 0,

    /// <summary>
    /// Fills the output viewport without bars by expanding the visible world area along the wider axis.
    /// </summary>
    Expand = 1,

    /// <summary>
    /// Fills the output viewport without bars by cropping the reference resolution along the narrower axis.
    /// </summary>
    Crop = 2,

    /// <summary>Stretches the reference resolution across the output viewport without bars.</summary>
    Stretch = 3,
}
