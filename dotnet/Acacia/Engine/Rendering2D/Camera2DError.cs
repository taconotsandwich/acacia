#nullable enable

namespace Acacia.Engine.Rendering2D;

/// <summary>Why a <see cref="Camera2D"/> refused a value or a call.</summary>
public enum Camera2DError : byte
{
    /// <summary>Entity is not alive.</summary>
    EntityDead = 0,

    /// <summary>Entity has no Camera2D component.</summary>
    MissingCamera = 1,

    /// <summary>Camera coordinate or world size input must be finite.</summary>
    NonFiniteInput = 2,

    /// <summary>Camera2D fitting requires positive finite world extents, pixel density and screen size.</summary>
    InvalidViewportFit = 3,

    /// <summary>Camera2D zoom must be finite and greater than zero.</summary>
    ZoomOutOfRange = 4,

    /// <summary>Camera2D viewport must be a non-empty rectangle inside the render target.</summary>
    ViewportOutOfRange = 5,

    /// <summary>Camera2D reference resolution width and height must be greater than zero.</summary>
    ReferenceResolutionOutOfRange = 6,
}
