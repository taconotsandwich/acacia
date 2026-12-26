namespace Acacia.Engine.Rendering2D;

/// <summary>How a <see cref="Camera2D"/> sizes its projection and render target.</summary>
public enum PixelScalingMode : byte
{
    /// <summary>
    /// Continuous orthographic view sized from the target viewport, pixels per unit, and zoom.
    /// </summary>
    Free = 0,

    /// <summary>
    /// Renders into an explicit virtual render target derived from
    /// <see cref="Camera2D.ReferenceResolution"/> and <see cref="Camera2D.FramingMode"/>, then
    /// composites into the output viewport with <see cref="Camera2D.UpscaleFilter"/> (letterbox or
    /// pillarbox bars take the camera background color).
    /// </summary>
    PixelPerfectViewport = 1,

    /// <summary>
    /// Renders at output resolution with an integer pixel zoom multiplier derived from
    /// <see cref="Camera2D.ReferenceResolution"/> and <see cref="Camera2D.FramingMode"/>.
    /// </summary>
    PixelPerfectDirect = 2,
}
