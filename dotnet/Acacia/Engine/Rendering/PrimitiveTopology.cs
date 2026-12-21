#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>Primitive assembly topology for <see cref="DrawMeshDesc"/>.</summary>
public enum PrimitiveTopology : byte
{
    PointList = 0,
    LineList = 1,
    LineStrip = 2,
    TriangleList = 3,
    TriangleStrip = 4,
}
