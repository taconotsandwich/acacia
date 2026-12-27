namespace Acacia.Engine.Rendering2D;

/// <summary>How a 2D renderer interacts with active <see cref="SpriteMask"/> stencil regions.</summary>
public enum SpriteMaskInteraction : byte
{
    /// <summary>Ignore sprite masks and draw unconditionally.</summary>
    None = 0,

    /// <summary>Draw only where at least one active <see cref="SpriteMask"/> covers the pixel.</summary>
    VisibleInsideMask = 1,

    /// <summary>Draw only where no active <see cref="SpriteMask"/> covers the pixel.</summary>
    VisibleOutsideMask = 2,
}
