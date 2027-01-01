#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>Primitive assembly topology for <see cref="DrawMeshDesc"/>.</summary>
public enum PrimitiveTopology : byte
{
    TriangleList = 0,
    TriangleStrip = 1,
    LineList = 2,
    LineStrip = 3,
    PointList = 4,
}
