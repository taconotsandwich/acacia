#nullable enable
using System.Numerics;

namespace Acacia.Engine.Rendering;

/// <summary>Descriptor for clearing attachments in a raster pass.</summary>
public readonly struct ClearDesc
{
    public ClearDesc() { }

    /// <summary>
    /// The numbers the pass's color outputs hold after the clear. They are linear and may exceed 1.
    /// </summary>
    public Vector4? Color { get; init; }

    public float? Depth { get; init; }
}
