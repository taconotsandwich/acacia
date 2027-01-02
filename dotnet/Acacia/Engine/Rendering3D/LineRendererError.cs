#nullable enable

namespace Acacia.Engine.Rendering3D;

/// <summary>Why a value of a <see cref="LineRenderer"/> or a <see cref="TrailRenderer"/> was refused.</summary>
public enum LineRendererError : byte
{
    /// <summary>A width is not finite, or negative.</summary>
    InvalidWidth = 0,

    /// <summary>A trail's time is not finite, or negative.</summary>
    InvalidTime = 1,

    /// <summary>A trail's least distance between points is not finite, or negative.</summary>
    InvalidVertexDistance = 2,

    /// <summary>A component of a color is not finite.</summary>
    InvalidColor = 3,

    /// <summary>A component of a point's position is not finite.</summary>
    NonFinitePosition = 4,

    /// <summary>The line has no point at the index.</summary>
    PointOutOfBounds = 5,
}
