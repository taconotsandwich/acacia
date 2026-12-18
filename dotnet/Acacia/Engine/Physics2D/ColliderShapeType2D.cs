#nullable enable

namespace Acacia.Engine.Physics2D;

/// <summary>
/// 2D collider shape kinds.
/// </summary>
public enum ColliderShapeType2D : byte
{
    Circle = 0,
    Box = 1,
    Capsule = 2,
    Polygon = 3,
    Edge = 4,
}
