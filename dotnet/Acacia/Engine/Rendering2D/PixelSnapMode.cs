namespace Acacia.Engine.Rendering2D;

/// <summary>How a <see cref="Camera2D"/> quantizes positions to its world texel grid.</summary>
public enum PixelSnapMode : byte
{
    /// <summary>
    /// No quantization; camera and sprite vertices move smoothly across subpixels.
    /// </summary>
    None = 0,

    /// <summary>
    /// Snaps the camera projection origin to integer multiples of the camera texel step.
    /// </summary>
    Transform = 1,

    /// <summary>
    /// Snaps both the camera projection origin and rendered sprite quad vertices to integer
    /// multiples of the camera texel step (affects sprites only; tilemaps, 2D terrain, lines,
    /// particles, and text are not vertex-snapped).
    /// </summary>
    Vertex = 2,
}
