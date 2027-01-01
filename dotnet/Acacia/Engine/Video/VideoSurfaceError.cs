namespace Acacia.Engine.Video;

/// <summary>Why a call on a <see cref="VideoSurface"/> was refused.</summary>
public enum VideoSurfaceError
{
    /// <summary>
    /// The document holds no surface this names: its element is gone, or the
    /// handle is <see cref="VideoSurface.None"/>. From
    /// <see cref="VideoSurface.Of"/>: the element presents no surface.
    /// </summary>
    UnknownSurface = 0,
}
