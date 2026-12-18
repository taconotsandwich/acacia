#nullable enable
using System.Numerics;

namespace Acacia.Engine.Physics2D;

/// <summary>
/// Result of a 2D raycast or shapecast.
/// </summary>
public readonly struct PhysicsHit2D
{
    public EntityRef Entity { get; }
    public Node? Node { get; }
    public Vector2 Point { get; }
    public Vector2 Normal { get; }
    public float Distance { get; }

    internal PhysicsHit2D(Vector2 point, Vector2 normal, float distance, EntityRef entity)
    {
        Entity = entity;
        Node = entity.Node;
        Point = point;
        Normal = normal;
        Distance = distance;
    }
}
