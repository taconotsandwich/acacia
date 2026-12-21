#nullable enable
using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Rendering;

/// <summary>Descriptor for clearing attachments in a raster pass.</summary>
public readonly struct ClearDesc
{
    public ClearDesc() { }

    public Color? Color { get; init; }

    public float? Depth { get; init; }
}
